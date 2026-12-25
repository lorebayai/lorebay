use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use axum::http::{Method, StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AuthState, NewAccount, NewOrg, OrgPersonJoin, OrgRole, ProfileChange, add_org_person,
    change_account_stop, change_profile, create_org,
};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy,
    ChangeConsumer, Entitlements, EntitlementsCapabilities, Event, FreedBytes, Limit, LimitSubject,
    PersonAddVia, PersonDetails, Preview, Refusal, RefusalKind, TenantDetails, TenantKind,
    TenantSlug, WriteAsk, WriteOperation, change_person, change_tenant, release_tenant_slug,
};
use lorebay_http::ListenerKind;
use lorebay_types::Secret;
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::super::helpers::{
    TestDatabase, agent_sign_in, auth_request, auth_request_on_listener, auth_request_with_headers,
    cli_sign_in, create_browser_session, response_json, token, with_database,
};
use super::driver::IdentityDriver;
use super::password_change::patch_by_code;

const PASSWORD: &str = "test-password";

struct DirectAddHost {
    fail_org: Option<Uuid>,
    fail_once: AtomicBool,
    policy_refusal: Option<Refusal>,
    entitlements_refusal: Option<Refusal>,
}

impl DirectAddHost {
    fn stop_once(org_id: Uuid) -> Self {
        Self {
            fail_org: Some(org_id),
            fail_once: AtomicBool::new(true),
            policy_refusal: None,
            entitlements_refusal: None,
        }
    }

    fn refusing_policy(refusal: Refusal) -> Self {
        Self {
            fail_org: None,
            fail_once: AtomicBool::new(false),
            policy_refusal: Some(refusal),
            entitlements_refusal: None,
        }
    }

    fn refusing_entitlements(refusal: Refusal) -> Self {
        Self {
            fail_org: None,
            fail_once: AtomicBool::new(false),
            policy_refusal: None,
            entitlements_refusal: Some(refusal),
        }
    }
}

impl CallerPolicy for DirectAddHost {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let answer = if call.operation == CallOperation::Write(WriteOperation::AddPerson)
            && call.person_add == Some(PersonAddVia::Caller)
            && let Some(refusal) = &self.policy_refusal
        {
            Allowance::Refused(refusal.clone())
        } else {
            Allowance::Allowed
        };
        Box::pin(async move { Ok(answer) })
    }
}

impl ChangeConsumer for DirectAddHost {
    fn name(&self) -> &str {
        "direct_add_host"
    }

    fn in_write<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        let stop = events.iter().any(|event| {
            event.kind == "person.added"
                && self.fail_org.is_some()
                && event.tenant_id == self.fail_org
        });
        Box::pin(async move {
            if stop && self.fail_once.swap(false, Ordering::SeqCst) {
                return Err(anyhow!("host stopped between writes"));
            }
            Ok(())
        })
    }
}

impl Entitlements for DirectAddHost {
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if ask.operation == WriteOperation::AddPerson
            && let Some(refusal) = &self.entitlements_refusal
        {
            let refusal = refusal.clone();
            return Box::pin(async move { Ok(Allowance::Refused(refusal)) });
        }
        Entitlements::allow(&AllowAll, tx, ask)
    }

    fn audit_enabled<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: chrono::DateTime<chrono::Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        AllowAll.audit_enabled(db, tenant_id, at)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[WriteOperation::AddPerson],
        }
    }

    fn limits<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        AllowAll.limits(db, subject)
    }

    fn preview<'a>(
        &'a self,
        _db: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        let refusal = if ask.operation == WriteOperation::AddPerson {
            self.entitlements_refusal.clone()
        } else {
            None
        };
        Box::pin(async move { Ok(Preview::builder().refusal(refusal).build()) })
    }

    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store: &'a lorebay_core::StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.check_store(tx, store)
    }

    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: lorebay_core::StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(tx, store_id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: lorebay_core::StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(tx, freed, origin)
    }
}

struct TwoOrgs {
    driver: IdentityDriver,
    alice_id: Uuid,
    bob_id: Uuid,
    acme_id: Uuid,
}

impl TwoOrgs {
    async fn setup(db: &TestDatabase) -> Result<Self> {
        let driver = IdentityDriver::database(db).await?;
        let alice_id = account_id(driver.state(), "alice").await?;
        let bob_id = account_id(driver.state(), "bob").await?;
        let acme = create_org(
            driver.state(),
            NewOrg::builder()
                .details(TenantDetails::new(
                    "Acme".to_owned(),
                    TenantSlug::try_from("acme".to_owned())?,
                )?)
                .creator(alice_id)
                .channel(ActorChannel::Web)
                .build(),
        )
        .await?;
        let studio = create_org(
            driver.state(),
            NewOrg::builder()
                .details(TenantDetails::new(
                    "Studio".to_owned(),
                    TenantSlug::try_from("studio".to_owned())?,
                )?)
                .creator(bob_id)
                .channel(ActorChannel::Web)
                .build(),
        )
        .await?;
        driver.state().org_tenant.set(studio.tenant.id.clone())?;
        Ok(Self {
            driver,
            alice_id,
            bob_id,
            acme_id: Uuid::parse_str(&acme.tenant.id)?,
        })
    }

    fn state(&self) -> &AuthState {
        self.driver.state()
    }
}

async fn account_id(state: &AuthState, username: &str) -> Result<Uuid> {
    let session = create_browser_session(state, username).await?;
    let profile = response_json(
        auth_request(
            state,
            Method::GET,
            "/me/profile",
            Value::Null,
            Some(token(&session)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(Uuid::parse_str(
        profile["id"].as_str().context("profile id")?,
    )?)
}

async fn create_account(
    orgs: &TwoOrgs,
    username: &str,
    name: &str,
    password: Option<&str>,
) -> Result<Uuid> {
    let store = orgs.driver.account_store();
    let id = store
        .create(
            None,
            NewAccount::builder()
                .username(username)
                .email(None)
                .password(password.map(|password| Secret::from(password.to_owned())))
                .build(),
        )
        .await?;
    let account = Uuid::parse_str(&id)?;
    change_profile(
        orgs.state(),
        account,
        ProfileChange::builder().name(name.to_owned()).build(),
    )
    .await?;
    let personal = orgs.driver.personal_tenant(username).await?;
    let people = orgs.driver.people_in(&personal.id).await?;
    let details = PersonDetails::new(username.to_owned(), name.to_owned())?;
    orgs.state()
        .library
        .run_write(async |write| {
            change_person(write, &personal.id, &people[0].id, details.clone()).await
        })
        .await?;
    Ok(account)
}

async fn listed_people(state: &AuthState, org: &str, bearer: &str) -> Result<Vec<Value>> {
    let response = auth_request(
        state,
        Method::GET,
        &format!("/namespaces/{org}/people"),
        Value::Null,
        Some(bearer),
    )
    .await?;
    let body = response_json(response, StatusCode::OK).await?;
    Ok(body["items"].as_array().context("items")?.clone())
}

async fn add_to_studio(
    state: &AuthState,
    bearer: &str,
    body: Value,
    status: StatusCode,
) -> Result<Value> {
    let path = "/namespaces/studio/people";
    let response = auth_request(state, Method::POST, path, body, Some(bearer)).await?;
    response_json(response, status).await
}

async fn refresh_cli(state: &AuthState, tokens: &Value) -> Result<Value> {
    let form = json!({"grant_type": "refresh_token", "client_id": "lorebay-cli",
        "refresh_token": tokens["refresh_token"]});
    let response = auth_request(state, Method::POST, "/oauth/token", form, None).await?;
    response_json(response, StatusCode::OK).await
}

fn setup_code(added: &Value) -> Result<String> {
    let url = Url::parse(added["setup_link"]["url"].as_str().context("setup link")?)?;
    assert_eq!(url.path(), "/sign-in/setup");
    let code = url.query_pairs().find(|(name, _)| name == "code");
    Ok(code.context("code")?.1.into_owned())
}

async fn assert_link_opens(state: &AuthState, code: &str) -> Result<()> {
    let path = format!("/me/setup-links/by-code?code={code}");
    let response = auth_request(state, Method::GET, &path, Value::Null, None).await?;
    let link = response_json(response, StatusCode::OK).await?;
    assert_eq!(link["username"], "lee");
    Ok(())
}

async fn add_to_acme_via_hosted(orgs: &TwoOrgs, role: OrgRole, name: &str) -> Result<String> {
    let session = create_browser_session(orgs.state(), "alice").await?;
    let alice_bearer = token(&session)?;
    let people = listed_people(orgs.state(), "acme", alice_bearer).await?;
    let alice_person = people[0]["id"].as_str().context("alice person")?.to_owned();
    let caller = Caller::builder()
        .account_id(Some(orgs.alice_id.to_string()))
        .tenant_id(orgs.acme_id.to_string())
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .agent(None)
        .agent_sign_in_id(None)
        .person_id(alice_person)
        .channel(Some(ActorChannel::Web))
        .build();
    let person = add_org_person(
        orgs.state(),
        OrgPersonJoin::builder()
            .tenant_id(orgs.acme_id)
            .actor_account_id(orgs.alice_id)
            .target_account_id(orgs.bob_id)
            .username("bob")
            .name(name)
            .role(role)
            .caller(caller)
            .build(),
    )
    .await?;
    Ok(person.id)
}

#[tokio::test]
async fn add_person_adds_new_person_when_username_is_free() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let session = create_browser_session(orgs.state(), "alice").await?;
        let bearer = token(&session)?;
        let key = Uuid::now_v7().to_string();
        let headers = [("Idempotency-Key", key.as_str())];
        let payload = json!({"name": "Lee Park", "username": "lee"});
        let first = response_json(
            auth_request_with_headers(
                orgs.state(),
                (Method::POST, "/namespaces/acme/people"),
                payload.clone(),
                Some(bearer),
                &headers,
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(first["outcome"], "done");
        assert_person_message(&first, "person.joined", ("Lee Park", "Acme"));
        assert_eq!(first["person"]["role"], "member");
        assert_eq!(first["person"]["username"], "lee");
        assert!(first.get("setup_link").is_none());
        let replay = response_json(
            auth_request_with_headers(
                orgs.state(),
                (Method::POST, "/namespaces/acme/people"),
                payload,
                Some(bearer),
                &headers,
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(replay, first);
        let people = listed_people(orgs.state(), "acme", bearer).await?;
        assert!(
            people
                .iter()
                .any(|p| p["username"] == "lee" && p["role"] == "member")
        );
        let cli = cli_sign_in(orgs.state(), "bob").await?;
        let cli_added = response_json(
            auth_request_on_listener(
                orgs.state(),
                ListenerKind::Public,
                (Method::POST, "/namespaces/studio/people"),
                json!({"name": "Sam Cho", "username": "sam"}),
                Some(token(&cli)?),
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(cli_added["message"], "Sam Cho is in Studio.");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_gives_setup_link_to_new_account() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let signed_in = cli_sign_in(orgs.state(), "bob").await?;
        let later = orgs.state().clock.now() + Duration::from_secs(24 * 3600);
        orgs.driver.set_time(later);
        let cli = refresh_cli(orgs.state(), &signed_in).await?;

        let lee = json!({"name": "Lee Park", "username": "lee"});
        let added = add_to_studio(orgs.state(), token(&cli)?, lee, StatusCode::CREATED).await?;

        assert_eq!(added["setup_link"]["username"], "lee");
        let expires: DateTime<Utc> =
            serde_json::from_value(added["setup_link"]["expires_at"].clone())?;
        let lifetime = expires - DateTime::<Utc>::from(later);
        assert!((lifetime - TimeDelta::hours(72)).abs() < TimeDelta::seconds(1));
        let code = setup_code(&added)?;
        let set = patch_by_code(&orgs.driver, &code, "lee chose this one").await?;
        response_json(set, StatusCode::OK).await?;
        let login = json!({"method": "password", "login": "lee", "password": "lee chose this one"});
        let session = auth_request(orgs.state(), Method::POST, "/me/sessions", login, None);
        response_json(session.await?, StatusCode::CREATED).await?;
        let again = patch_by_code(&orgs.driver, &code, "and then another").await?;
        let refused = response_json(again, StatusCode::CONFLICT).await?;
        assert_eq!(refused["code"], "setup_link.ended");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_repeat_says_setup_link_is_not_shown_again() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let cli = cli_sign_in(orgs.state(), "bob").await?;
        let key = Uuid::now_v7().to_string();
        let headers = [("Idempotency-Key", key.as_str())];
        let request = (Method::POST, "/namespaces/studio/people");
        let lee = json!({"name": "Lee Park", "username": "lee"});
        let bearer = Some(token(&cli)?);
        let first =
            auth_request_with_headers(orgs.state(), request.clone(), lee.clone(), bearer, &headers);
        let first = response_json(first.await?, StatusCode::CREATED).await?;

        let repeat = auth_request_with_headers(orgs.state(), request, lee, bearer, &headers);
        let repeat = response_json(repeat.await?, StatusCode::CREATED).await?;

        assert!(repeat.get("setup_link").is_none());
        assert_eq!(
            repeat["notice"],
            "The setup link for lee can't be shown again, so make another."
        );
        assert_eq!(repeat["person"], first["person"]);
        assert_eq!(
            listed_people(orgs.state(), "studio", token(&cli)?)
                .await?
                .len(),
            2
        );
        assert_link_opens(orgs.state(), &setup_code(&first)?).await
    })
    .await
}

#[tokio::test]
async fn add_person_gives_no_setup_link_to_sign_up_account_new_to_org() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        create_account(&orgs, "cho", "Sam Cho", Some(PASSWORD)).await?;
        let cli = cli_sign_in(orgs.state(), "bob").await?;

        let sam = json!({"name": "Sam Cho", "id": "cho"});
        let added = add_to_studio(orgs.state(), token(&cli)?, sam, StatusCode::CREATED).await?;

        assert!(added.get("setup_link").is_none());
        assert!(added.get("notice").is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_gives_no_setup_link_to_stopped_account_new_to_org() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let account = create_account(&orgs, "cho", "Sam Cho", None).await?;
        stop_account(orgs.state(), account).await?;
        let cli = cli_sign_in(orgs.state(), "bob").await?;

        let sam = json!({"name": "Sam Cho", "id": "cho"});
        let added = add_to_studio(orgs.state(), token(&cli)?, sam, StatusCode::CREATED).await?;

        assert!(added.get("setup_link").is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_gives_setup_link_to_former_member_without_password_or_identity() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let account = create_account(&orgs, "cho", "Sam Cho", None).await?;
        let cli = cli_sign_in(orgs.state(), "bob").await?;
        join_remove_and_stop_cho(orgs.state(), token(&cli)?, account).await?;

        let sam = json!({"name": "Sam Cho"});
        let added = add_to_studio(orgs.state(), token(&cli)?, sam, StatusCode::CREATED).await?;

        assert_eq!(added["setup_link"]["username"], "cho");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_gives_no_setup_link_to_former_member_with_linked_sign_in() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let account = create_account(&orgs, "cho", "Sam Cho", None).await?;
        orgs.driver
            .seed_identity(account, "https://issuer.example", "cho", None)
            .await?;
        let cli = cli_sign_in(orgs.state(), "bob").await?;
        join_remove_and_stop_cho(orgs.state(), token(&cli)?, account).await?;

        let sam = json!({"name": "Sam Cho"});
        let added = add_to_studio(orgs.state(), token(&cli)?, sam, StatusCode::CREATED).await?;

        assert!(added.get("setup_link").is_none(), "{added}");
        Ok(())
    })
    .await
}

async fn join_remove_and_stop_cho(state: &AuthState, bearer: &str, account: Uuid) -> Result<()> {
    let cho = json!({"name": "Sam Cho", "id": "cho"});
    let added = add_to_studio(state, bearer, cho, StatusCode::CREATED).await?;
    let person = added["person"]["id"].as_str().context("person id")?;
    let path = format!("/namespaces/studio/people/{person}");
    let confirm = json!({"confirm": true});
    let removed = auth_request(state, Method::DELETE, &path, confirm, Some(bearer)).await?;
    response_json(removed, StatusCode::OK).await?;
    stop_account(state, account).await
}

async fn stop_account(state: &AuthState, account: Uuid) -> Result<()> {
    state
        .library
        .run_write(async |write| change_account_stop(write, account, true).await)
        .await
}

#[tokio::test]
async fn add_person_finishes_when_first_run_stopped_between_writes() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let studio = orgs.state().org_tenant.get().context("studio")?;
        let host = Arc::new(DirectAddHost::stop_once(Uuid::parse_str(studio)?));
        let state = orgs.driver.host_state(host.clone(), host)?;
        let cli = cli_sign_in(&state, "bob").await?;
        let bearer = token(&cli)?;
        let payload = json!({"name": "Lee Park", "username": "lee"});
        let status = StatusCode::INTERNAL_SERVER_ERROR;
        add_to_studio(&state, bearer, payload.clone(), status).await?;
        assert_eq!(listed_people(&state, "studio", bearer).await?.len(), 1);

        let rerun = add_to_studio(&state, bearer, payload, StatusCode::CREATED).await?;

        assert_eq!(rerun["message"], "Lee Park is in Studio.");
        assert_eq!(rerun["person"]["role"], "member");
        let people = listed_people(&state, "studio", bearer).await?;
        assert_eq!(people.len(), 2);
        assert!(people.iter().any(|p| p["username"] == "lee"));
        assert_link_opens(&state, &setup_code(&rerun)?).await
    })
    .await
}

#[tokio::test]
async fn add_person_restores_former_member_under_same_id() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let bob_person_id = add_to_acme_via_hosted(&orgs, OrgRole::Admin, "bob").await?;
        let session = create_browser_session(orgs.state(), "alice").await?;
        let bearer = token(&session)?;
        response_json(
            auth_request(
                orgs.state(),
                Method::DELETE,
                &format!("/namespaces/acme/people/{bob_person_id}"),
                json!({"confirm": true}),
                Some(bearer),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        change_profile(
            orgs.state(),
            orgs.bob_id,
            ProfileChange::builder()
                .username(TenantSlug::try_from("bobby".to_owned())?)
                .build(),
        )
        .await?;
        let restored = response_json(
            auth_request(
                orgs.state(),
                Method::POST,
                "/namespaces/acme/people",
                json!({"name": "bob"}),
                Some(bearer),
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(restored["person"]["id"], bob_person_id);
        assert_eq!(restored["person"]["role"], "member");
        assert_eq!(restored["person"]["username"], "bobby");
        assert_eq!(restored["message"], "bob is in Acme.");
        Ok(())
    })
    .await
}

async fn setup_shared_name_candidates(orgs: &TwoOrgs, bearer: &str) -> Result<String> {
    change_profile(
        orgs.state(),
        orgs.bob_id,
        ProfileChange::builder().name("Lee Park".to_owned()).build(),
    )
    .await?;
    let bob_person_id = add_to_acme_via_hosted(orgs, OrgRole::Member, "Lee Park").await?;
    response_json(
        auth_request(
            orgs.state(),
            Method::DELETE,
            &format!("/namespaces/acme/people/{bob_person_id}"),
            json!({"confirm": true}),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    create_account(orgs, "carol", "Lee Park", Some(PASSWORD)).await?;
    Ok(bob_person_id)
}

#[tokio::test]
async fn add_person_lists_choices_when_name_is_shared() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let session = create_browser_session(orgs.state(), "alice").await?;
        let bearer = token(&session)?;
        let bob_person_id = setup_shared_name_candidates(&orgs, bearer).await?;
        let problem = response_json(
            auth_request(
                orgs.state(),
                Method::POST,
                "/namespaces/acme/people",
                json!({"name": "Lee Park"}),
                Some(bearer),
            )
            .await?,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(problem["code"], "validation.failed");
        assert_eq!(
            problem["detail"],
            "Several people are named Lee Park, so add one with --id."
        );
        let errors = problem["errors"].as_array().context("errors")?;
        assert_eq!(errors.len(), 2);
        assert!(errors.iter().any(|e| {
            e["detail"]
                .as_str()
                .unwrap_or_default()
                .contains(&bob_person_id)
        }));
        assert!(
            errors
                .iter()
                .any(|e| e["detail"].as_str().unwrap_or_default().contains("carol"))
        );
        for (id_value, expected_username) in [(bob_person_id.as_str(), "bob"), ("carol", "carol")] {
            let added = response_json(
                auth_request(
                    orgs.state(),
                    Method::POST,
                    "/namespaces/acme/people",
                    json!({"name": "Lee Park", "id": id_value}),
                    Some(bearer),
                )
                .await?,
                StatusCode::CREATED,
            )
            .await?;
            assert_eq!(added["person"]["username"], expected_username);
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_keeps_accounts_apart_when_names_differ_in_accent() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        create_account(&orgs, "jose", "José García", Some(PASSWORD)).await?;
        let session = create_browser_session(orgs.state(), "alice").await?;
        for (body, status, code) in [
            (
                json!({"name": "Jose García"}),
                StatusCode::UNPROCESSABLE_ENTITY,
                "person.username_required",
            ),
            (
                json!({"name": "Jose García", "id": "jose"}),
                StatusCode::NOT_FOUND,
                "not_found.generic",
            ),
        ] {
            let request = ("/namespaces/acme/people", body, token(&session)?);
            assert_add_refusal(orgs.state(), request, (status, code)).await?;
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_changes_nothing_when_person_is_in() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let cli = cli_sign_in(orgs.state(), "bob").await?;
        let bearer = token(&cli)?;
        let people = listed_people(orgs.state(), "studio", bearer).await?;

        let body = json!({"name": "bob"});
        let response = add_to_studio(orgs.state(), bearer, body, StatusCode::OK).await?;

        assert_eq!(response["person"]["id"], people[0]["id"]);
        assert_eq!(response["person"]["role"], "admin");
        assert_person_message(&response, "person.already_in", ("bob", "Studio"));
        assert!(response.get("setup_link").is_none());
        Ok(())
    })
    .await
}

fn assert_person_message(body: &Value, code: &str, (name, org): (&str, &str)) {
    let verb = if code == "person.joined" {
        "is in"
    } else {
        "is already in"
    };
    assert_eq!(body["message"], format!("{name} {verb} {org}."));
    assert_eq!(body["message_code"], code);
    assert_eq!(body["message_values"], json!({"name": name, "org": org}));
}

#[tokio::test]
async fn add_person_refuses_member_and_makes_no_account() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        add_to_acme_via_hosted(&orgs, OrgRole::Member, "bob").await?;
        let bob_session = create_browser_session(orgs.state(), "bob").await?;
        let bob_bearer = token(&bob_session)?;
        let refused = response_json(
            auth_request(
                orgs.state(),
                Method::POST,
                "/namespaces/acme/people",
                json!({"name": "Lee Park", "username": "lee"}),
                Some(bob_bearer),
            )
            .await?,
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refused["code"], "access.role_not_allowed");
        let studio_add = response_json(
            auth_request(
                orgs.state(),
                Method::POST,
                "/namespaces/studio/people",
                json!({"name": "Lee Park", "username": "lee"}),
                Some(bob_bearer),
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(studio_add["message"], "Lee Park is in Studio.");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn add_person_refuses_unfinished_account_of_another_org() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let host = Arc::new(DirectAddHost::stop_once(orgs.acme_id));
        let state = orgs.driver.host_state(host.clone(), host)?;
        let alice = create_browser_session(&state, "alice").await?;
        let stopped = auth_request(
            &state,
            Method::POST,
            "/namespaces/acme/people",
            json!({"name": "Lee Park", "username": "lee"}),
            Some(token(&alice)?),
        )
        .await?;
        assert_eq!(stopped.status(), StatusCode::INTERNAL_SERVER_ERROR);
        for (body, status, code) in [
            (
                json!({"name": "Lee Park"}),
                StatusCode::UNPROCESSABLE_ENTITY,
                "person.username_required",
            ),
            (
                json!({"name": "Lee Park", "id": "lee"}),
                StatusCode::NOT_FOUND,
                "not_found.generic",
            ),
        ] {
            let hidden = response_json(
                auth_request(
                    &state,
                    Method::POST,
                    "/namespaces/acme/people",
                    body,
                    Some(token(&alice)?),
                )
                .await?,
                status,
            )
            .await?;
            assert_eq!(hidden["code"], code);
        }
        let bob = create_browser_session(&state, "bob").await?;
        let refused = response_json(
            auth_request(
                &state,
                Method::POST,
                "/namespaces/studio/people",
                json!({"name": "Lee Park", "username": "lee"}),
                Some(token(&bob)?),
            )
            .await?,
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(refused["code"], "tenant.slug_taken");
        Ok(())
    })
    .await
}

async fn rename_acme_and_free_slug(state: &AuthState, orgs: &TwoOrgs) -> Result<()> {
    let acme_id_str = orgs.acme_id.to_string();
    let renamed = TenantDetails::new(
        "Acme Two".to_owned(),
        TenantSlug::try_from("acme-two".to_owned())?,
    )?;
    state
        .library
        .run_write(async |write| {
            let tenant = change_tenant(write, None, &acme_id_str, renamed, TenantKind::Org).await?;
            release_tenant_slug(write.transaction(), &tenant, "acme").await
        })
        .await?;
    create_org(
        state,
        NewOrg::builder()
            .details(TenantDetails::new(
                "New Acme".to_owned(),
                TenantSlug::try_from("acme".to_owned())?,
            )?)
            .creator(orgs.bob_id)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn add_person_follows_org_id_when_slug_moved() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let host = Arc::new(DirectAddHost::stop_once(orgs.acme_id));
        let state = orgs.driver.host_state(host.clone(), host)?;
        let alice = create_browser_session(&state, "alice").await?;
        let stopped = auth_request(
            &state,
            Method::POST,
            "/namespaces/acme/people",
            json!({"name": "Lee Park", "username": "lee"}),
            Some(token(&alice)?),
        )
        .await?;
        assert_eq!(stopped.status(), StatusCode::INTERNAL_SERVER_ERROR);
        rename_acme_and_free_slug(&state, &orgs).await?;
        let bob = create_browser_session(&state, "bob").await?;
        let taken = response_json(
            auth_request(
                &state,
                Method::POST,
                "/namespaces/acme/people",
                json!({"name": "Lee Park", "username": "lee"}),
                Some(token(&bob)?),
            )
            .await?,
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(taken["code"], "tenant.slug_taken");
        let finished = response_json(
            auth_request(
                &state,
                Method::POST,
                "/namespaces/acme-two/people",
                json!({"name": "Lee Park", "username": "lee"}),
                Some(token(&alice)?),
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(finished["message"], "Lee Park is in Acme Two.");
        Ok(())
    })
    .await
}

async fn assert_add_refusal(
    state: &AuthState,
    (path, body, bearer): (&str, Value, &str),
    (status, code): (StatusCode, &str),
) -> Result<()> {
    let problem = response_json(
        auth_request(state, Method::POST, path, body, Some(bearer)).await?,
        status,
    )
    .await?;
    assert_eq!(problem["code"], code, "{path}");
    Ok(())
}

#[tokio::test]
async fn add_person_refuses_with_documented_code() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let session = create_browser_session(orgs.state(), "alice").await?;
        let bearer = token(&session)?;
        let cases = [
            (
                "/namespaces/acme/people",
                json!({"name": "Unknown Person"}),
                StatusCode::UNPROCESSABLE_ENTITY,
                "person.username_required",
            ),
            (
                "/namespaces/acme/people",
                json!({"name": "alice", "username": "alice"}),
                StatusCode::CONFLICT,
                "tenant.slug_taken",
            ),
            (
                "/namespaces/acme/people",
                json!({"name": "Lee", "id": "x", "username": "lee"}),
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            ),
            (
                "/namespaces/alice/people",
                json!({"name": "Lee", "username": "lee"}),
                StatusCode::CONFLICT,
                "tenant.personal_namespace",
            ),
            (
                "/namespaces/studio/people",
                json!({"name": "Lee", "username": "lee"}),
                StatusCode::NOT_FOUND,
                "not_found.generic",
            ),
        ];
        for (path, body, status, code) in cases {
            assert_add_refusal(orgs.state(), (path, body, bearer), (status, code)).await?;
        }
        let cli = cli_sign_in(orgs.state(), "bob").await?;
        let (_, agent) = agent_sign_in(orgs.state(), token(&cli)?, "Scribe").await?;
        let body = json!({"name": "Lee", "username": "lee"});
        assert_add_refusal(
            orgs.state(),
            ("/namespaces/studio/people", body, token(&agent)?),
            (StatusCode::FORBIDDEN, "caller.person_only"),
        )
        .await
    })
    .await
}

#[tokio::test]
async fn add_person_answers_with_host_refusal() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup(db).await?;
        let alice = create_browser_session(orgs.state(), "alice").await?;
        let bearer = token(&alice)?;
        let policy_host = Arc::new(DirectAddHost::refusing_policy(
            Refusal::builder()
                .kind(RefusalKind::Rule)
                .code("host.own_way")
                .sentence("Add people through the host.")
                .build(),
        ));
        let limit_host = Arc::new(DirectAddHost::refusing_entitlements(
            Refusal::builder()
                .kind(RefusalKind::Limit)
                .code("host.member_limit")
                .sentence("This org is full.")
                .build(),
        ));
        for (host_arc, status, code) in [
            (policy_host, StatusCode::FORBIDDEN, "host.own_way"),
            (
                limit_host,
                StatusCode::PAYMENT_REQUIRED,
                "host.member_limit",
            ),
        ] {
            let state = orgs.driver.host_state(host_arc.clone(), host_arc)?;
            let problem = response_json(
                auth_request(
                    &state,
                    Method::POST,
                    "/namespaces/acme/people",
                    json!({"name": "Lee Park", "username": "lee"}),
                    Some(bearer),
                )
                .await?,
                status,
            )
            .await?;
            assert_eq!(problem["code"], code);
        }
        let allowed = response_json(
            auth_request(
                orgs.state(),
                Method::POST,
                "/namespaces/acme/people",
                json!({"name": "Lee Park", "username": "lee"}),
                Some(bearer),
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(allowed["message"], "Lee Park is in Acme.");
        Ok(())
    })
    .await
}
