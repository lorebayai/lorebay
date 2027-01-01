use std::future::ready;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, join};
use lorebay_auth::{
    AuthState, OrgTenant, PeopleSource, WEB_API_SURFACE, caller_resolver, delete_account,
};
use lorebay_core::{
    Caller, CallerResolver, FileStreams, LibraryState, PreviewError, Refusal, RefusalKind,
};
use lorebay_http::{ClientIp, ListenerKind, ProblemSettings, apply_problems};
use lorebay_problem::ExitCodes;
use lorebay_storage::{BlobStore, KeyProvider, Root, ScopeKeys, Settings as StorageSettings};
use lorebay_types::Clock;
use lorebay_web_api::{
    ClientHints, GrantRequest, IssueItem, OpenedGrant, OpenedTab, RenewItem, UploadSlots,
    WebApiState,
};
use sea_orm::sea_query::LockType;
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

use super::super::helpers::{
    agent_sign_in, auth_request, auth_request_with_headers, cli_sign_in, create_browser_session,
    hold_row, pending_device_code, response_json, token, verbatim, wait_for_database_lock_waiters,
    with_database,
};
use super::person_add::{
    DirectAddHost, TwoOrgs, add_to_studio, create_account, listed_people, stop_account,
};

const PEOPLE: &str = "/namespaces/studio/people";

#[derive(Clone)]
struct WebState {
    library: LibraryState,
    callers: Arc<dyn CallerResolver>,
    files: FileStreams,
    uploads: Arc<UploadSlots>,
}

impl WebApiState for WebState {
    fn library(&self) -> &LibraryState {
        &self.library
    }

    fn live_agent_tools(&self, _: &str, _: &str) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn caller_time_zone(&self, _: &str) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(ready(Ok(None)))
    }

    fn caller_resolver(&self) -> &dyn CallerResolver {
        self.callers.as_ref()
    }

    fn file_streams(&self) -> &FileStreams {
        &self.files
    }

    fn upload_slots(&self) -> &UploadSlots {
        &self.uploads
    }

    fn issue_preview_grants<'a>(
        &'a self,
        _: &'a Caller,
        _: &'a str,
        _: &'a [GrantRequest],
        _: Option<&'a ClientHints>,
    ) -> BoxFuture<'a, Result<Vec<IssueItem>, PreviewError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn renew_preview_grants<'a>(
        &'a self,
        _: &'a Caller,
        _: &'a str,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<RenewItem>, PreviewError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn open_preview_grant<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<OpenedGrant>>> {
        Box::pin(ready(Ok(None)))
    }

    fn open_tab_grant<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<OpenedTab>>> {
        Box::pin(ready(Ok(None)))
    }

    fn renew_tab_grant<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<DateTime<Utc>>, PreviewError>> {
        Box::pin(ready(Ok(None)))
    }
}

/// Bob, Studio's admin, in a browser, and the agent that asks for them.
struct Asker {
    browser: Value,
    agent: Value,
}

impl Asker {
    async fn setup(state: &AuthState) -> Result<Self> {
        let cli = cli_sign_in(state, "bob").await?;
        let (_, agent) = agent_sign_in(state, token(&cli)?, "Scribe").await?;
        let browser = create_browser_session(state, "bob").await?;
        Ok(Self { browser, agent })
    }

    async fn ask(&self, state: &AuthState, body: Value) -> Result<Response> {
        auth_request(state, Method::POST, PEOPLE, body, Some(token(&self.agent)?)).await
    }

    /// Asks and gives the waiting request's ID.
    async fn asked(&self, state: &AuthState, body: Value) -> Result<String> {
        let response = self.ask(state, body).await?;
        let answer = response_json(response, StatusCode::ACCEPTED).await?;
        assert_eq!(answer["outcome"], "waiting", "{answer}");
        Ok(answer["request"]["id"]
            .as_str()
            .context("request id")?
            .to_owned())
    }

    fn bearer(&self) -> Result<&str> {
        token(&self.browser)
    }
}

fn lee() -> Value {
    json!({"name": "Lee Park", "username": "lee"})
}

fn web_router(orgs: &TwoOrgs, state: &AuthState) -> Result<Router> {
    let parts = orgs.driver.parts();
    let keys = ScopeKeys::new(
        state.database.clone(),
        parts
            .get::<Arc<dyn KeyProvider>>()
            .context("key provider")?,
        parts.get::<Arc<dyn Clock>>().context("clock")?,
        &StorageSettings::default(),
    );
    let blobs = parts.get::<Arc<dyn BlobStore>>().context("blob store")?;
    let web = WebState {
        library: state.library.clone(),
        callers: caller_resolver(parts, WEB_API_SURFACE)?,
        files: FileStreams::new(blobs, keys, Root::new("lorebay")?),
        uploads: Arc::default(),
    };
    Ok(apply_problems(
        lorebay_web_api::routes(&lorebay_core::RequestSizes::new(
            &web.library().settings().core,
            lorebay_http::HttpLimits::default().body_limit,
        ))
        .with_state(web),
        ProblemSettings::builder()
            .host("Lorebay")
            .exit_codes(ExitCodes::Include)
            .build(),
    ))
}

async fn web(
    (orgs, state): (&TwoOrgs, &AuthState),
    (method, path): (Method, &str),
    bearer: &str,
) -> Result<Response> {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .extension(ListenerKind::Internal)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {bearer}"))
        .body(Body::from("{}"))?;
    Ok(web_router(orgs, state)?.oneshot(request).await?)
}

async fn step_up_approval(
    (orgs, state): (&TwoOrgs, &AuthState),
    bearer: &str,
    id: &str,
) -> Result<StatusCode> {
    let body = json!({
        "request": id,
        "decision": "approve",
        "password": orgs.driver.password(),
    });
    let response = auth_request(
        state,
        Method::POST,
        "/namespaces/studio/step-ups",
        body,
        Some(bearer),
    )
    .await?;
    Ok(response.status())
}

async fn approve(
    server: (&TwoOrgs, &AuthState),
    bearer: &str,
    id: &str,
    status: StatusCode,
) -> Result<Value> {
    step_up_approval(server, bearer, id).await?;
    let path = format!("/namespaces/studio/requests/{id}/approve");
    let response = web(server, (Method::POST, &path), bearer).await?;
    response_json(response, status).await
}

async fn read_request(server: (&TwoOrgs, &AuthState), bearer: &str, id: &str) -> Result<Value> {
    let path = format!("/namespaces/studio/requests/{id}");
    let response = web(server, (Method::GET, &path), bearer).await?;
    response_json(response, StatusCode::OK).await
}

async fn lees(state: &AuthState, bearer: &str) -> Result<Vec<Value>> {
    let mut people = listed_people(state, "studio", bearer).await?;
    people.retain(|person| person["name"] == "Lee Park");
    Ok(people)
}

/// Acme's admin can take `lee` only while no account holds it.
async fn assert_username_free(state: &AuthState) -> Result<()> {
    let session = create_browser_session(state, "alice").await?;
    let path = "/namespaces/acme/people";
    let response = auth_request(state, Method::POST, path, lee(), Some(token(&session)?)).await?;
    response_json(response, StatusCode::CREATED).await?;
    Ok(())
}

async fn assert_still_waiting(
    server: (&TwoOrgs, &AuthState),
    bearer: &str,
    id: &str,
) -> Result<()> {
    let request = read_request(server, bearer, id).await?;
    assert_eq!(request["status"], "pending", "{request}");
    Ok(())
}

#[tokio::test]
async fn approve_add_person_adds_new_person_and_gives_no_setup_link() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let key = Uuid::now_v7().to_string();
        let headers = [("Idempotency-Key", key.as_str())];
        let agent = Some(token(&bob.agent)?);
        let ask = (Method::POST, PEOPLE);
        let first = auth_request_with_headers(state, ask.clone(), lee(), agent, &headers).await?;
        let first = response_json(first, StatusCode::ACCEPTED).await?;
        let id = first["request"]["id"].as_str().context("request id")?;
        assert!(lees(state, bob.bearer()?).await?.is_empty());

        let shown = read_request((&orgs, state), bob.bearer()?, id).await?;
        assert!(shown.to_string().contains("\"lee\""), "{shown}");
        let approved = approve((&orgs, state), bob.bearer()?, id, StatusCode::OK).await?;

        assert!(!approved.to_string().contains("setup_link"), "{approved}");
        let added = lees(state, bob.bearer()?).await?;
        assert_eq!(added.len(), 1);
        assert_eq!(added[0]["role"], "member");
        let again = auth_request_with_headers(state, ask, lee(), agent, &headers).await?;
        let again = response_json(again, StatusCode::ACCEPTED).await?;
        assert_eq!(again["request"]["id"], id);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn read_add_person_request_withholds_names_from_others() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob.asked(state, lee()).await?;
        let body = json!({"name": "alice", "id": "alice"});
        add_to_studio(state, bob.bearer()?, body, StatusCode::CREATED).await?;
        let alice = create_browser_session(state, "alice").await?;

        let shown = read_request((&orgs, state), token(&alice)?, &id).await?;

        assert!(!shown.to_string().contains("Lee Park"), "{shown}");
        assert!(!shown.to_string().contains("\"lee\""), "{shown}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_add_person_finishes_after_stop_between_writes() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let studio = orgs.state().org_tenant.get().context("studio")?;
        let host = Arc::new(DirectAddHost::stop_once(Uuid::parse_str(studio)?));
        let state = orgs.driver.host_state(host.clone(), host)?;
        let bob = Asker::setup(&state).await?;
        let id = bob.asked(&state, lee()).await?;
        let stopped = StatusCode::INTERNAL_SERVER_ERROR;
        approve((&orgs, &state), bob.bearer()?, &id, stopped).await?;
        assert!(lees(&state, bob.bearer()?).await?.is_empty());
        assert_still_waiting((&orgs, &state), bob.bearer()?, &id).await?;

        approve((&orgs, &state), bob.bearer()?, &id, StatusCode::OK).await?;

        assert_eq!(lees(&state, bob.bearer()?).await?.len(), 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn concurrent_approvals_make_one_account_one_person_one_decision() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob.asked(state, lee()).await?;
        assert_eq!(
            step_up_approval((&orgs, state), bob.bearer()?, &id).await?,
            StatusCode::CREATED
        );
        let studio = Uuid::parse_str(state.org_tenant.get().context("studio")?)?;
        let held = hold_row(observer, "space_tenant", ("id", studio), LockType::Update).await?;
        let click = || web_status((&orgs, state), bob.bearer(), &id);
        orgs.driver.take_events();

        let release = async {
            wait_for_database_lock_waiters(db.database.connection(), 2, |_| true).await?;
            held.rollback().await?;
            Ok::<_, anyhow::Error>(())
        };
        let (released, (first, second)) = join(release, join(click(), click())).await;

        released?;
        let mut statuses = [first?, second?];
        statuses.sort();
        // The second click waits for the first, then answers the decision already made.
        assert_eq!(statuses, [StatusCode::OK, StatusCode::OK]);
        assert_eq!(lees(state, bob.bearer()?).await?.len(), 1);
        let events = orgs.driver.take_events();
        let count = |kind| events.iter().filter(|event| event.kind == kind).count();
        assert_eq!(
            (count("account.created"), count("request.resolved")),
            (1, 1)
        );
        Ok(())
    })
    .await
}

async fn web_status(
    server: (&TwoOrgs, &AuthState),
    bearer: Result<&str>,
    id: &str,
) -> Result<StatusCode> {
    let path = format!("/namespaces/studio/requests/{id}/approve");
    let response = web(server, (Method::POST, &path), bearer?).await?;
    let status = response.status();
    to_bytes(response.into_body(), usize::MAX).await?;
    Ok(status)
}

#[tokio::test]
async fn approve_add_person_refuses_demoted_approver_with_no_account() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob.asked(state, lee()).await?;
        let bob_person = listed_people(state, "studio", bob.bearer()?).await?[0]["id"].clone();
        let body = json!({"name": "alice", "id": "alice"});
        let alice_person = add_to_studio(state, bob.bearer()?, body, StatusCode::CREATED).await?;
        let alice_person = alice_person["person"]["id"].as_str().context("alice")?;
        change_role(state, bob.bearer()?, alice_person, "admin").await?;
        let alice = create_browser_session(state, "alice").await?;
        let bob_person = bob_person.as_str().context("bob")?;
        change_role(state, token(&alice)?, bob_person, "member").await?;

        let refused = StatusCode::FORBIDDEN;
        let answer = approve((&orgs, state), bob.bearer()?, &id, refused).await?;

        assert_eq!(answer["code"], "access.role_not_allowed", "{answer}");
        assert_still_waiting((&orgs, state), bob.bearer()?, &id).await?;
        assert_username_free(state).await
    })
    .await
}

#[tokio::test]
async fn approve_add_person_refuses_stopped_approver_with_no_account() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob.asked(state, lee()).await?;
        stop_account(state, orgs.bob_id).await?;

        let refused = StatusCode::UNAUTHORIZED;
        approve((&orgs, state), bob.bearer()?, &id, refused).await?;

        assert_username_free(state).await
    })
    .await
}

async fn change_role(state: &AuthState, bearer: &str, person: &str, role: &str) -> Result<()> {
    let path = format!("{PEOPLE}/{person}");
    let body = json!({"role": role});
    let response = auth_request(state, Method::PATCH, &path, body, Some(bearer)).await?;
    response_json(response, StatusCode::OK).await?;
    Ok(())
}

#[tokio::test]
async fn approve_add_person_waits_for_browser_click_with_no_account() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob.asked(state, lee()).await?;
        let cli = cli_sign_in(state, "bob").await?;

        let waits = StatusCode::ACCEPTED;
        approve((&orgs, state), token(&cli)?, &id, waits).await?;

        assert_still_waiting((&orgs, state), bob.bearer()?, &id).await?;
        assert_username_free(state).await
    })
    .await
}

#[tokio::test]
async fn approve_add_person_refuses_when_stranger_takes_username() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob.asked(state, lee()).await?;
        assert_username_free(state).await?;

        let refused = StatusCode::CONFLICT;
        let answer = approve((&orgs, state), bob.bearer()?, &id, refused).await?;

        assert_eq!(answer["code"], "tenant.slug_taken", "{answer}");
        assert_still_waiting((&orgs, state), bob.bearer()?, &id).await?;
        assert!(lees(state, bob.bearer()?).await?.is_empty());
        Ok(())
    })
    .await
}

fn host_refusal(code: &'static str) -> Refusal {
    Refusal::builder()
        .kind(RefusalKind::Rule)
        .code(code)
        .sentence(verbatim("Add people through the host."))
        .build()
}

/// The ask is refused with this code and raises no request.
async fn assert_ask_refused(
    state: &AuthState,
    bob: &Asker,
    (status, code): (StatusCode, &str),
) -> Result<()> {
    let answer = response_json(bob.ask(state, lee()).await?, status).await?;
    assert_eq!(answer["code"], code, "{answer}");
    assert!(answer.get("request").is_none(), "{answer}");
    Ok(())
}

#[tokio::test]
async fn ask_add_person_refuses_when_host_or_server_refuses_the_add() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let bob = Asker::setup(orgs.state()).await?;
        let policy = Arc::new(DirectAddHost::refusing_policy(host_refusal("host.own_way")));
        let state = orgs.driver.host_state(policy.clone(), policy)?;
        assert_ask_refused(&state, &bob, (StatusCode::FORBIDDEN, "host.own_way")).await?;
        let mut users_file = orgs.state().clone();
        users_file.people_source = PeopleSource::UsersFile;
        let allowing = Arc::new(DirectAddHost::stop_once(Uuid::nil()));
        let entitlements = allowing.clone();
        let users_file = orgs
            .driver
            .host_state_over(&users_file, allowing, entitlements)?;
        let refused = (StatusCode::CONFLICT, "person.users_file");
        assert_ask_refused(&users_file, &bob, refused).await
    })
    .await
}

#[tokio::test]
async fn approve_add_person_refuses_over_limit_with_no_account() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let refusal = host_refusal("host.limit");
        let limit = Arc::new(DirectAddHost::refusing_entitlements(refusal));
        let state = orgs.driver.host_state(limit.clone(), limit)?;
        let bob = Asker::setup(&state).await?;
        let id = bob.asked(&state, lee()).await?;

        let refused = StatusCode::FORBIDDEN;
        let answer = approve((&orgs, &state), bob.bearer()?, &id, refused).await?;

        assert_eq!(answer["code"], "host.limit", "{answer}");
        assert_still_waiting((&orgs, &state), bob.bearer()?, &id).await?;
        assert_username_free(orgs.state()).await
    })
    .await
}

#[tokio::test]
async fn ask_add_person_refuses_in_personal_namespace_without_raising_request() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let mut state = orgs
            .driver
            .state_releasing(&["personal_spaces", "profile"])?;
        let browser = create_browser_session(&state, "bob").await?;
        let bearer = Some(token(&browser)?);
        let (path, _) = pending_device_code(&state).await?;
        let response = auth_request(&state, Method::GET, &path, Value::Null, bearer).await?;
        let details = response_json(response, StatusCode::OK).await?;
        let personal = details["namespaces"]
            .as_array()
            .context("namespaces")?
            .iter()
            .find(|row| row["slug"] == "bob")
            .context("bob's namespace")?;
        state.org_tenant = OrgTenant::default();
        state
            .org_tenant
            .set(personal["id"].as_str().context("namespace id")?.to_owned())?;
        let bob = Asker::setup(&state).await?;
        let response = auth_request(
            &state,
            Method::POST,
            "/namespaces/bob/people",
            lee(),
            Some(token(&bob.agent)?),
        )
        .await?;
        let refused = response_json(response, StatusCode::CONFLICT).await?;
        assert_eq!(refused["code"], "tenant.personal_namespace", "{refused}");
        let response = web(
            (&orgs, &state),
            (Method::GET, "/namespaces/bob/requests"),
            bob.bearer()?,
        )
        .await?;
        let waiting = response_json(response, StatusCode::OK).await?;
        assert_eq!(waiting["items"], json!([]), "{waiting}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ask_add_person_refuses_when_sponsor_is_not_admin() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let admin = create_browser_session(state, "bob").await?;
        let body = json!({"name": "alice", "id": "alice"});
        add_to_studio(state, token(&admin)?, body, StatusCode::CREATED).await?;
        let cli = cli_sign_in(state, "alice").await?;
        let (_, agent) = agent_sign_in(state, token(&cli)?, "Scout").await?;
        let browser = create_browser_session(state, "alice").await?;
        let alice = Asker { browser, agent };

        let refused = (StatusCode::FORBIDDEN, "access.role_not_allowed");

        assert_ask_refused(state, &alice, refused).await
    })
    .await
}

#[tokio::test]
async fn declined_add_after_stop_leaves_username_to_same_org_only() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let studio = orgs.state().org_tenant.get().context("studio")?;
        let host = Arc::new(DirectAddHost::stop_once(Uuid::parse_str(studio)?));
        let state = orgs.driver.host_state(host.clone(), host)?;
        let bob = Asker::setup(&state).await?;
        let id = bob.asked(&state, lee()).await?;
        let stopped = StatusCode::INTERNAL_SERVER_ERROR;
        approve((&orgs, &state), bob.bearer()?, &id, stopped).await?;
        let decline = format!("/namespaces/studio/requests/{id}/decline");
        let declined = web((&orgs, &state), (Method::POST, &decline), bob.bearer()?).await?;
        response_json(declined, StatusCode::OK).await?;

        let alice = create_browser_session(&state, "alice").await?;
        let other = (Method::POST, "/namespaces/acme/people");
        let other = auth_request(&state, other.0, other.1, lee(), Some(token(&alice)?)).await?;
        let other = response_json(other, StatusCode::CONFLICT).await?;

        assert_eq!(other["code"], "tenant.slug_taken", "{other}");
        add_to_studio(&state, bob.bearer()?, lee(), StatusCode::CREATED).await?;
        Ok(())
    })
    .await
}

/// Kim, once in Studio, then removed and stopped.
async fn former_member(orgs: &TwoOrgs, bob: &Asker) -> Result<(Uuid, String)> {
    let account = create_account(orgs, "kim", "Kim", None).await?;
    let body = json!({"name": "Kim", "id": "kim"});
    let added = add_to_studio(orgs.state(), bob.bearer()?, body, StatusCode::CREATED).await?;
    let person = added["person"]["id"].as_str().context("kim")?.to_owned();
    let path = format!("{PEOPLE}/{person}");
    let state = orgs.state();
    let body = json!({"confirm": true});
    let removed = auth_request(state, Method::DELETE, &path, body, Some(bob.bearer()?)).await?;
    assert!(removed.status().is_success(), "{}", removed.status());
    stop_account(state, account).await?;
    Ok((account, person))
}

#[tokio::test]
async fn approve_add_person_refuses_existing_account_after_people_source_changes() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let id = bob
            .asked(state, json!({"name": "alice", "id": "alice"}))
            .await?;
        let before = listed_people(state, "studio", bob.bearer()?).await?;
        let mut users_file = state.clone();
        users_file.people_source = PeopleSource::UsersFile;
        let allowing = Arc::new(DirectAddHost::stop_once(Uuid::nil()));
        let users_file = orgs
            .driver
            .host_state_over(&users_file, allowing.clone(), allowing)?;

        let answer = approve(
            (&orgs, &users_file),
            bob.bearer()?,
            &id,
            StatusCode::CONFLICT,
        )
        .await?;

        assert_eq!(answer["code"], "person.users_file", "{answer}");
        assert_still_waiting((&orgs, &users_file), bob.bearer()?, &id).await?;
        let after = listed_people(state, "studio", bob.bearer()?).await?;
        assert_eq!(after, before);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_add_person_restores_former_member_as_member() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let (_, person) = former_member(&orgs, &bob).await?;
        let id = bob.asked(state, json!({"name": "Kim"})).await?;

        let approved = approve((&orgs, state), bob.bearer()?, &id, StatusCode::OK).await?;

        assert!(!approved.to_string().contains("setup_link"), "{approved}");
        let people = listed_people(state, "studio", bob.bearer()?).await?;
        let kim = people.iter().find(|row| row["id"] == person.as_str());
        assert_eq!(kim.context("kim is back")?["role"], "member");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn read_add_person_request_closes_when_person_is_already_in() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let body = json!({"name": "alice", "id": "alice"});
        add_to_studio(state, bob.bearer()?, body, StatusCode::CREATED).await?;
        let id = bob.asked(state, json!({"name": "alice"})).await?;

        let shown = read_request((&orgs, state), bob.bearer()?, &id).await?;

        let made_none = "No change was made. alice is already in Studio.";
        assert_eq!(shown["reason"], made_none, "{shown}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_add_person_withdraws_when_the_account_is_deleted() -> Result<()> {
    with_database(async |db| {
        let orgs = TwoOrgs::setup_step_up(db).await?;
        let state = orgs.state();
        let bob = Asker::setup(state).await?;
        let (account, _) = former_member(&orgs, &bob).await?;
        let id = bob.asked(state, json!({"name": "Kim"})).await?;
        delete_account(state, account).await?;

        let gone = StatusCode::CONFLICT;
        let answer = approve((&orgs, state), bob.bearer()?, &id, gone).await?;

        assert_eq!(answer["code"], "request.already_withdrawn", "{answer}");
        Ok(())
    })
    .await
}
