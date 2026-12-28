use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::FromRef;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AuthState, NewAccount, NewSetupLink, OrgRole, PasswordSet, PreparedPassword,
    SetupLinkGiven, SignUpAsk, SignUpCapabilities, SignUpMode, SignUpPolicy, create_setup_link,
    default_account_store, delete_account, deleting_accounts_in, prepare_password, set_password_in,
};
use lorebay_core::{SetupLinkSpaceOffer, SpaceRole};
use lorebay_server::{Server, ServerBuilder, ServerConfig};
use lorebay_types::Secret;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend};
use serde_json::{Value, json};
use tokio::task::{JoinHandle, yield_now};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::auth_boundary::SESSION_DEVICE;
use crate::helpers::{Fixture, ListenerAddresses};
use crate::listeners::{configure, serve};
use crate::web_proxy::serve as serve_web;

const EMAIL: &str = "alice@example.com";
const PASSWORD: &str = "café station password";
const REPLACEMENT: &str = "the replacement password";
const NOTICE_POLL: Duration = Duration::from_millis(25);
const NOTICE_TIMEOUT: Duration = Duration::from_secs(15);

#[tokio::test]
async fn password_sign_in_checks_the_stored_hash() {
    let (fixture, serving, internal, auth) = start(|builder, _| builder).await;
    let account = create_account(&auth).await;
    let client = Client::builder().no_proxy().build().unwrap();
    let attempt = async |login: &str, password: &str, address: u8| {
        sign_in(&client, internal, login, password, address).await
    };

    for login in ["alice", " alice "] {
        assert_signed_in(attempt(login, "cafe\u{301} station password", 1).await);
    }
    let failure = failed(attempt("alice", "wrong password", 1).await).await;
    assert_eq!(failed(attempt("unknown", PASSWORD, 1).await).await, failure);
    assert_eq!(failed(attempt(EMAIL, PASSWORD, 1).await).await, failure);

    let unchanged = prepare(&auth, account, PASSWORD).await;
    assert_signed_in(attempt("alice", PASSWORD, 1).await);
    assert_eq!(
        apply(&auth, account, &unchanged).await,
        PasswordSet::Unchanged
    );
    let replacement = prepare(&auth, account, REPLACEMENT).await;
    assert_eq!(
        apply(&auth, account, &replacement).await,
        PasswordSet::Changed
    );
    assert_signed_in(attempt("alice", REPLACEMENT, 1).await);
    assert_eq!(failed(attempt("alice", PASSWORD, 1).await).await, failure);

    AccountInbound::new(auth.clone())
        .change_account_email(account, EMAIL, DateTime::<Utc>::from(auth.clock.now()))
        .await
        .unwrap();
    assert_signed_in(attempt(" Alice@Example.COM ", REPLACEMENT, 1).await);
    for index in 0..9 {
        let login = if index % 2 == 0 {
            " Alice@EXAMPLE.com "
        } else {
            EMAIL
        };
        assert_eq!(
            failed(attempt(login, "wrong password", index + 10).await).await,
            failure
        );
    }
    let locked = attempt("ALICE@example.com", REPLACEMENT, 30).await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        locked.json::<Value>().await.unwrap()["code"],
        "sign_in.locked"
    );
    stop(fixture, serving).await;
}

#[tokio::test]
async fn deleted_account_has_no_password() {
    let (fixture, serving, internal, auth) = start(|builder, _| builder).await;
    let account = create_account(&auth).await;
    let client = Client::builder().no_proxy().build().unwrap();
    assert_signed_in(sign_in(&client, internal, "alice", PASSWORD, 1).await);
    delete_account(&auth, account).await.unwrap();
    failed(sign_in(&client, internal, "alice", PASSWORD, 1).await).await;
    stop(fixture, serving).await;
}

#[tokio::test]
async fn password_sign_in_succeeds_when_host_supplies_default_account_store() {
    let (fixture, serving, internal, auth) =
        start(|builder, _| builder.account_store(default_account_store())).await;
    create_account(&auth).await;
    let client = Client::builder().no_proxy().build().unwrap();
    let response = sign_in(&client, internal, "alice", PASSWORD, 1).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let session = response.json::<Value>().await.unwrap();
    assert_eq!(session["outcome"], "done");
    assert_eq!(session["session"]["method"], "password");
    stop(fixture, serving).await;
}

#[tokio::test]
async fn password_sign_in_succeeds_twice_for_account_made_before_rounds_were_raised() {
    let (mut fixture, serving, _, auth) =
        start_fixture(Fixture::new().await, |builder, _| builder).await;
    create_account(&auth).await;
    serving.abort();
    let _ = serving.await;
    fixture.config.sign_in.advanced.password_hash.rounds = Some(3);
    let (fixture, serving, (_, internal, _), _) =
        start_fixture(fixture, |builder, _| builder).await;
    let client = Client::builder().no_proxy().build().unwrap();

    assert_signed_in(sign_in(&client, internal, "alice", PASSWORD, 1).await);
    assert_signed_in(sign_in(&client, internal, "alice", PASSWORD, 1).await);

    stop(fixture, serving).await;
}

#[tokio::test]
async fn accepting_a_setup_link_gives_no_added_update() {
    let (fixture, serving, internal, auth) = start(|builder, _| builder).await;
    let client = Client::builder().no_proxy().build().unwrap();
    let link = give_link(&auth, None).await;
    let (inviter, person) = join(&auth, &client, internal, "yuna", &link).await;
    let plans = create_space(&client, internal, &inviter, "Plans").await;
    let person = Uuid::parse_str(person["id"].as_str().unwrap()).unwrap();
    let offered = SetupLinkSpaceOffer::builder()
        .space_id(Uuid::parse_str(plans["id"].as_str().unwrap()).unwrap())
        .role(SpaceRole::Contributor)
        .given_by(Some(person))
        .given_at(Some(Utc::now()))
        .build();
    let offer = NewSetupLink::builder()
        .tenant_id(Uuid::parse_str(auth.org_tenant.get().unwrap()).unwrap())
        .role(OrgRole::Member)
        .issued_by(Some(person))
        .spaces(Some(vec![offered]))
        .build();
    let link = create_setup_link(&auth, offer).await.unwrap();
    let (newcomer, _) = join(&auth, &client, internal, "omar", &link).await;

    let later = create_space(&client, internal, &inviter, "Later").await;
    let slug = later["slug"].as_str().unwrap();
    let members = format!("http://{internal}/v1/namespaces/team/spaces/{slug}/members");
    let added = json!({"person": "omar", "role": "contributor"});
    create(&client, members, &inviter, added).await;

    // Events are read in order, so once this addition shows, the join has had its turn.
    let page = join_notice(&client, internal, &newcomer).await;
    assert_eq!(
        page.matches("You were added to ").count(),
        page.matches("You were added to Later").count(),
        "the join gave an update: {page}"
    );
    stop(fixture, serving).await;
}

#[tokio::test]
async fn setup_link_creates_a_database_account() {
    let (fixture, serving, internal, auth) = start(|builder, config| {
        assert_eq!(config.identity.sign_up, SignUpMode::InviteOnly);
        builder
    })
    .await;
    let client = Client::builder().no_proxy().build().unwrap();
    let link = give_link(&auth, None).await;
    let invited =
        signed_up(sign_up(&client, internal, &link, "ren", "réne@example.com").await).await;
    let repeated = sign_up(&client, internal, &link, "ren-again", "new@example.com").await;
    assert_problem(repeated, StatusCode::CONFLICT, "setup_link.ended").await;

    create_account(&auth).await;
    let other = sign_in(&client, internal, "alice", PASSWORD, 1)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let refused = accept_link(&client, internal, &other, &link).await;
    assert_problem(refused, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_joined(accept_link(&client, internal, &invited, &link).await, "ren").await;
    assert_signed_in(sign_in(&client, internal, "ren", PASSWORD, 1).await);
    failed(sign_in(&client, internal, "réne@example.com", PASSWORD, 1).await).await;

    check_addressed_sign_up(&auth, &client, internal).await;
    check_ended_links(&auth, &client, internal, &other).await;
    check_deleted_account_link(&auth, &client, internal).await;
    check_sign_up_rollback(&auth, &client, internal).await;
    stop(fixture, serving).await;
    check_host_sign_up(&client).await;
}

/// A new account accepts the link; returns its session and its person in the org.
async fn join(
    auth: &AuthState,
    client: &Client,
    internal: SocketAddr,
    username: &str,
    link: &SetupLinkGiven,
) -> (Value, Value) {
    let account = NewAccount::builder()
        .username(username)
        .email(None::<String>)
        .password(Some(Secret::from(PASSWORD.to_owned())))
        .build();
    auth.account_store().create(None, account).await.unwrap();
    let signed_in = sign_in(client, internal, username, PASSWORD, 9).await;
    let session = signed_in.json::<Value>().await.unwrap();
    let joined = accept_link(client, internal, &session, link).await;
    assert_eq!(joined.status(), StatusCode::CREATED);
    let mut body = joined.json::<Value>().await.unwrap();
    (session, body["person"].take())
}

async fn create_space(client: &Client, internal: SocketAddr, session: &Value, name: &str) -> Value {
    let spaces = format!("http://{internal}/v1/namespaces/team/spaces");
    create(client, spaces, session, json!({"name": name})).await
}

async fn create(client: &Client, url: String, session: &Value, body: Value) -> Value {
    let token = session["access_token"].as_str().unwrap();
    let request = client.post(url).bearer_auth(token).json(&body);
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

async fn inbox(client: &Client, internal: SocketAddr, session: &Value) -> String {
    let token = session["access_token"].as_str().unwrap();
    let url = format!("http://{internal}/v1/namespaces/team/inbox");
    let response = client.get(url).bearer_auth(token).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.text().await.unwrap()
}

async fn join_notice(client: &Client, internal: SocketAddr, session: &Value) -> String {
    timeout(NOTICE_TIMEOUT, async {
        loop {
            let page = inbox(client, internal, session).await;
            if page.contains("You were added to ") {
                return page;
            }
            sleep(NOTICE_POLL).await;
        }
    })
    .await
    .unwrap()
}

async fn check_addressed_sign_up(auth: &AuthState, client: &Client, internal: SocketAddr) {
    let address = "J\u{30c}@example.com";
    let named = give_link(auth, Some(address.into())).await;
    let wrong = sign_up(client, internal, &named, "rene", "other@example.com").await;
    assert_problem(wrong, StatusCode::FORBIDDEN, "sign_up.not_allowed").await;
    let invited = signed_up(sign_up(client, internal, &named, "rene", address).await).await;
    assert_eq!(invited["email"], "ǰ@example.com");
    for login in [address, " ǰ@EXAMPLE.COM "] {
        assert_signed_in(sign_in(client, internal, login, PASSWORD, 1).await);
    }
    assert_joined(
        accept_link(client, internal, &invited, &named).await,
        "rene",
    )
    .await;

    let duplicate = give_link(auth, None).await;
    let response = sign_up(client, internal, &duplicate, "ren-next", "ǰ@example.com").await;
    let body = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(body["errors"][0]["field"], "email");
    assert_eq!(
        body["errors"][0]["detail"],
        "An account already uses this address."
    );
}

async fn check_ended_links(auth: &AuthState, client: &Client, internal: SocketAddr, other: &Value) {
    let used = give_link(auth, None).await;
    assert_joined(accept_link(client, internal, other, &used).await, "alice").await;
    let expired = issue_link(auth, None, Duration::from_nanos(1)).await;
    assert!(expired.expires_at <= DateTime::<Utc>::from(auth.clock.now()));
    for link in [&used, &expired] {
        let response = sign_up(client, internal, link, "late", "late@example.com").await;
        assert_problem(response, StatusCode::CONFLICT, "setup_link.ended").await;
    }
}

async fn check_deleted_account_link(auth: &AuthState, client: &Client, internal: SocketAddr) {
    let address = "leaving@example.com";
    let link = give_link(auth, Some(address.into())).await;
    signed_up(sign_up(client, internal, &link, "leaving", address).await).await;
    let renewed = give_link(auth, Some(address.into())).await;
    assert_eq!(renewed.id, link.id);
    assert!(renewed.code.is_none());
    let account: Uuid = auth
        .account_store()
        .check_password(None, "leaving", &Secret::from(PASSWORD.to_owned()))
        .await
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();
    delete_account(auth, account).await.unwrap();
    timeout(NOTICE_TIMEOUT, async {
        while !deleting_accounts_in(auth.database.connection(), &[account])
            .await
            .unwrap()
            .is_empty()
        {
            yield_now().await;
        }
    })
    .await
    .unwrap();
    let replacement = give_link(auth, Some(address.into())).await;
    assert_ne!(replacement.id, link.id);
    assert!(replacement.code.is_some());
    let refused = sign_up(client, internal, &link, "newcomer", address).await;
    assert_problem(refused, StatusCode::CONFLICT, "setup_link.ended").await;
}

async fn check_sign_up_rollback(auth: &AuthState, client: &Client, internal: SocketAddr) {
    let address = "retry@example.com";
    let link = give_link(auth, Some(address.into())).await;
    let attempt = || {
        sign_up_request(client, format!("http://{internal}/v1/me/account"))
            .header("Lorebay-Client-Address", "192.0.2.2")
            .json(&sign_up_body(&link, "retry", address))
            .send()
    };
    fail_session_insert(auth, true).await;
    assert_problem(
        attempt().await.unwrap(),
        StatusCode::INTERNAL_SERVER_ERROR,
        "server.internal",
    )
    .await;
    fail_session_insert(auth, false).await;
    failed(sign_in(client, internal, "retry", PASSWORD, 2).await).await;
    let signed = signed_up(attempt().await.unwrap()).await;
    assert_joined(accept_link(client, internal, &signed, &link).await, "retry").await;
}

#[expect(
    clippy::disallowed_methods,
    reason = "Sea Query cannot install or remove triggers"
)]
async fn fail_session_insert(auth: &AuthState, enable: bool) {
    let write = auth.database.begin_write().await.unwrap();
    let statements: &[&str] = match (write.get_database_backend(), enable) {
        (DbBackend::Sqlite, true) => &[
            "CREATE TRIGGER test_fail_session BEFORE INSERT ON session BEGIN SELECT RAISE(ABORT, 'test session insert failure'); END",
        ],
        (DbBackend::Sqlite, false) => &["DROP TRIGGER test_fail_session"],
        (DbBackend::Postgres, true) => &[
            "CREATE FUNCTION test_fail_session() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'test session insert failure'; END; $$ LANGUAGE plpgsql",
            "CREATE TRIGGER test_fail_session BEFORE INSERT ON session FOR EACH ROW EXECUTE FUNCTION test_fail_session()",
        ],
        (DbBackend::Postgres, false) => &[
            "DROP TRIGGER test_fail_session ON session",
            "DROP FUNCTION test_fail_session()",
        ],
        (backend, _) => panic!("unsupported test database: {backend:?}"),
    };
    for statement in statements {
        write.execute_unprepared(statement).await.unwrap();
    }
    auth.database.commit_write(write).await.unwrap();
}

async fn give_link(auth: &AuthState, email: Option<String>) -> SetupLinkGiven {
    issue_link(auth, email, auth.settings.links.setup_link).await
}

async fn issue_link(auth: &AuthState, email: Option<String>, lifetime: Duration) -> SetupLinkGiven {
    create_setup_link(
        auth,
        NewSetupLink::builder()
            .tenant_id(Uuid::parse_str(auth.org_tenant.get().unwrap()).unwrap())
            .role(OrgRole::Member)
            .lifetime(lifetime)
            .email(email)
            .build(),
    )
    .await
    .unwrap()
}

async fn sign_up(
    client: &Client,
    internal: SocketAddr,
    link: &SetupLinkGiven,
    username: &str,
    email: &str,
) -> Response {
    sign_up_request(client, format!("http://{internal}/v1/me/account"))
        .header("Lorebay-Client-Address", "192.0.2.1")
        .json(&sign_up_body(link, username, email))
        .send()
        .await
        .unwrap()
}

fn sign_up_request(client: &Client, url: String) -> RequestBuilder {
    client.post(url).header("Lorebay-Device", SESSION_DEVICE)
}

fn sign_up_body(link: &SetupLinkGiven, username: &str, email: &str) -> Value {
    json!({
        "code": link.code,
        "email": email,
        "name": "Ren Park",
        "password": Secret::from(PASSWORD),
        "time_zone": "Asia/Seoul",
        "username": username
    })
}

struct HostPolicy;

impl SignUpPolicy for HostPolicy {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder().mode(SignUpMode::Open).build()
    }

    fn may_sign_up<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        Box::pin(async move { Ok(ask.address == "invited@example.com") })
    }
}

async fn check_host_sign_up(client: &Client) {
    let internal = Arc::new(OnceLock::new());
    let upstream = Router::new().fallback({
        let client = client.clone();
        let internal = internal.clone();
        move |headers: HeaderMap, Json(body): Json<Value>| async move {
            let internal = internal.get().unwrap();
            let address = headers["x-forwarded-for"].to_str().unwrap();
            let answer = sign_up_request(&client, format!("http://{internal}/v1/me/account"))
                .header("Lorebay-Client-Address", address)
                .json(&body)
                .send()
                .await
                .unwrap();
            (answer.status(), Json(answer.json::<Value>().await.unwrap())).into_response()
        }
    });
    let (origin, upstream) = serve_web(upstream).await;
    let mut fixture = Fixture::new().await;
    fixture.config.web_process_url = Some(origin);
    fixture.config.http.trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()];
    fixture.config.sign_in.advanced.links.tries_per_hour = Some(3);
    let (fixture, serving, (public, api, _), auth) = start_fixture(fixture, |builder, _| {
        builder.sign_up_policy(Arc::new(HostPolicy))
    })
    .await;
    internal.set(api).unwrap();
    let public = public.unwrap();
    let discovery = client
        .get(format!("http://{public}/api/v1/discovery"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(discovery["capabilities"]["bot_check"], Value::Null);
    let link = give_link(&auth, None).await;
    check_host_refusals(client, api, &auth, &link).await;
    check_proxy_limit(client, public, &link).await;
    upstream.abort();
    stop(fixture, serving).await;
}

async fn check_host_refusals(
    client: &Client,
    api: SocketAddr,
    auth: &AuthState,
    link: &SetupLinkGiven,
) {
    let account = create_account(auth).await;
    AccountInbound::new(auth.clone())
        .change_account_email(account, EMAIL, DateTime::<Utc>::from(auth.clock.now()))
        .await
        .unwrap();
    let request = || sign_up_request(client, format!("http://{api}/v1/me/account"));
    let mut code_free = sign_up_body(link, "invited", "invited@example.com");
    code_free.as_object_mut().unwrap().remove("code");
    code_free["unexpected"] = json!(true);
    let response = request().json(&code_free).send().await.unwrap();
    assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
    code_free.as_object_mut().unwrap().remove("unexpected");
    let response = request().json(&code_free).send().await.unwrap();
    assert_problem(response, StatusCode::FORBIDDEN, "sign_up.not_allowed").await;
    for (username, email) in [
        ("someone", EMAIL),
        ("alice", "refused@example.com"),
        ("someone", "refused@example.com"),
    ] {
        let body = sign_up_body(link, username, email);
        let response = request().json(&body).send().await.unwrap();
        assert_problem(response, StatusCode::FORBIDDEN, "sign_up.not_allowed").await;
    }
}

async fn check_proxy_limit(client: &Client, public: SocketAddr, link: &SetupLinkGiven) {
    let body = sign_up_body(link, "invited", "invited@example.com");
    let attempt = |body: Value, address: &str| {
        client
            .post(format!("http://{public}/sign-up"))
            .header("X-Forwarded-For", address)
            .json(&body)
            .send()
    };
    let mut refused = body.clone();
    refused["email"] = json!("refused@example.com");
    for _ in 0..3 {
        let response = attempt(refused.clone(), "192.0.2.1").await.unwrap();
        assert_problem(response, StatusCode::FORBIDDEN, "sign_up.not_allowed").await;
    }
    let locked = attempt(body.clone(), "192.0.2.1").await.unwrap();
    assert_problem(locked, StatusCode::TOO_MANY_REQUESTS, "sign_in.locked").await;
    let response = attempt(body, "192.0.2.2").await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let answer = response.json::<Value>().await.unwrap();
    assert_eq!(answer["session"]["method"], "password");
}

async fn signed_up(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["outcome"], "done");
    assert_eq!(body["email_confirmation"], "not_needed");
    assert_eq!(body["session"]["method"], "password");
    assert_eq!(body["sign_up"].as_str().unwrap().len(), 43);
    for field in ["access_token", "refresh_token", "expires_at"] {
        assert!(
            body[field].as_str().is_some_and(|value| !value.is_empty()),
            "{field}"
        );
    }
    body
}

async fn accept_link(
    client: &Client,
    internal: SocketAddr,
    session: &Value,
    link: &SetupLinkGiven,
) -> Response {
    client
        .post(format!("http://{internal}/v1/namespaces/team/people"))
        .bearer_auth(session["access_token"].as_str().unwrap())
        .json(&json!({"setup_link":link.id, "revision":link.revision, "code":link.code}))
        .send()
        .await
        .unwrap()
}

async fn assert_joined(response: Response, username: &str) {
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response.json::<Value>().await.unwrap()["person"]["username"],
        username
    );
}

pub(super) async fn assert_problem(response: Response, status: StatusCode, code: &str) -> Value {
    assert_eq!(response.status(), status);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["code"], code);
    body
}

pub(super) async fn start(
    build_host: impl FnOnce(ServerBuilder, &ServerConfig) -> ServerBuilder,
) -> (
    Fixture,
    JoinHandle<anyhow::Result<()>>,
    SocketAddr,
    AuthState,
) {
    let (fixture, serving, (_, internal, _), auth) =
        start_fixture(Fixture::new().await, build_host).await;
    (fixture, serving, internal, auth)
}

async fn start_fixture(
    mut fixture: Fixture,
    build_host: impl FnOnce(ServerBuilder, &ServerConfig) -> ServerBuilder,
) -> (
    Fixture,
    JoinHandle<anyhow::Result<()>>,
    ListenerAddresses,
    AuthState,
) {
    configure(&mut fixture.config);
    let auth = Arc::new(OnceLock::new());
    let captured = Arc::clone(&auth);
    let builder = build_host(Server::builder(fixture.config.clone()), &fixture.config);
    let (serving, addresses) = serve(builder.initialize(move |state| {
        captured.set(AuthState::from_ref(state)).unwrap();
        Ok(())
    }))
    .await;
    (fixture, serving, addresses, auth.get().unwrap().clone())
}

pub(super) async fn stop(fixture: Fixture, serving: JoinHandle<anyhow::Result<()>>) {
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

pub(super) async fn create_account(auth: &AuthState) -> Uuid {
    auth.account_store()
        .create(
            None,
            NewAccount::builder()
                .username("alice")
                .email(Some(EMAIL.to_owned()))
                .password(Some(Secret::from(PASSWORD.to_owned())))
                .build(),
        )
        .await
        .unwrap()
        .parse()
        .unwrap()
}

async fn prepare(auth: &AuthState, account: Uuid, password: &str) -> PreparedPassword {
    prepare_password(auth, Some(account), Secret::from(password.to_owned()))
        .await
        .unwrap()
}

async fn apply(auth: &AuthState, account: Uuid, prepared: &PreparedPassword) -> PasswordSet {
    let transaction = auth.database.begin_write().await.unwrap();
    let outcome = set_password_in(&transaction, account, prepared)
        .await
        .unwrap();
    auth.database.commit_write(transaction).await.unwrap();
    outcome
}

pub(super) async fn sign_in(
    client: &Client,
    internal: SocketAddr,
    login: &str,
    password: &str,
    address: u8,
) -> Response {
    client
        .post(format!("http://{internal}/v1/me/sessions"))
        .header("Lorebay-Client-Address", format!("192.0.2.{address}"))
        .header("Lorebay-Device", SESSION_DEVICE)
        .json(&json!({"method":"password","login":login,"password":Secret::from(password)}))
        .send()
        .await
        .unwrap()
}

async fn failed(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["code"], "sign_in.failed");
    body
}

fn assert_signed_in(response: Response) {
    assert_eq!(response.status(), StatusCode::CREATED);
}
