use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::{Router, extract::FromRef};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AuthState, NewAccount, NewSetupLink, OrgRole, SetupLinkGiven,
    create_setup_link, read_setup_link_by_confirm_code_in,
};
use lorebay_core::{ChangeConsumer, Event};
use lorebay_database::begin_read;
use lorebay_jobs::ProcessRole;
use lorebay_notifications::CONFIRM_LINK_TYPE_KEY;
use lorebay_server::{ConfirmLinkPage, HostRoute, Listener};
use lorebay_testkit::MailStub;
use lorebay_types::{Secret, sha256_hex};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SimpleExpr};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::auth_boundary::SESSION_DEVICE;
use crate::helpers::{
    Fixture, ListenerAddresses, browser_session, network_cli_credentials, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};
use crate::notifications::configure_security_email;

const INVITED: &str = "invited@example.com";
const REQUESTER: &str = "alice@example.com";
const WEB: &str = "http://localhost:8080/web";
const OTHER_DEVICE: &str = "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI";
const MAIL_BUDGET: Duration = Duration::from_secs(15);
const NOT_FOUND: &str = "not_found.generic";

#[derive(Default)]
struct ConfirmEvents(AtomicUsize);

impl ChangeConsumer for ConfirmEvents {
    fn name(&self) -> &str {
        "confirm_test"
    }

    fn in_write<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        let count = events
            .iter()
            .filter(|event| event.kind == CONFIRM_LINK_TYPE_KEY)
            .count();
        self.0.fetch_add(count, Ordering::Relaxed);
        Box::pin(async { Ok(()) })
    }
}

struct ConfirmServer {
    fixture: Fixture,
    serving: JoinHandle<Result<()>>,
    addresses: ListenerAddresses,
    auth: AuthState,
    client: Client,
    events: Arc<ConfirmEvents>,
}

impl ConfirmServer {
    async fn start(mut fixture: Fixture, routes: Vec<HostRoute>) -> Self {
        configure(&mut fixture.config);
        let auth = Arc::new(OnceLock::new());
        let captured = auth.clone();
        let events = Arc::new(ConfirmEvents::default());
        let builder = users_file_builder(fixture.config.clone())
            .routes(routes)
            .on_change(vec![events.clone()])
            .initialize(move |state| {
                captured.set(AuthState::from_ref(state)).unwrap();
                Ok(())
            });
        let (serving, addresses) = serve(builder).await;
        Self {
            fixture,
            serving,
            addresses,
            auth: auth.get().unwrap().clone(),
            client: Client::builder().no_proxy().build().unwrap(),
            events,
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("http://{}{path}", self.addresses.1))
    }

    async fn issue(&self, email: &str) -> SetupLinkGiven {
        create_setup_link(
            &self.auth,
            NewSetupLink::builder()
                .tenant_id(self.tenant())
                .role(OrgRole::Member)
                .email(Some(email.to_owned()))
                .build(),
        )
        .await
        .unwrap()
    }

    fn tenant(&self) -> Uuid {
        self.auth.org_tenant.get().unwrap().parse().unwrap()
    }

    async fn browser(&self, name: &str, email: &str) -> (Uuid, String) {
        let account = self
            .auth
            .account_store()
            .create(
                None,
                NewAccount::builder()
                    .username(name)
                    .email(Some(email.to_owned()))
                    .password(Some(Secret::from("test-password".to_owned())))
                    .build(),
            )
            .await
            .unwrap()
            .parse()
            .unwrap();
        (account, browser_session(self.addresses.1, name).await)
    }

    fn confirm(&self, link: Uuid) -> RequestBuilder {
        self.request(Method::POST, &confirm_path(link))
    }

    fn read(&self, code: &str) -> RequestBuilder {
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("code", code)
            .finish();
        self.request(Method::GET, &format!("/v1/me/setup-links/by-code?{query}"))
    }

    fn accept(&self, link: &SetupLinkGiven, code: &str, token: &str) -> RequestBuilder {
        self.request(Method::POST, "/v1/namespaces/team/people")
            .bearer_auth(token)
            .json(&json!({"setup_link":link.id, "revision":link.revision, "code":code}))
    }

    async fn stop(self) {
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}

fn confirm_path(link: Uuid) -> String {
    format!("/v1/me/setup-links/{link}/confirm-links")
}

async fn email_fixture(stub: &MailStub) -> Result<Fixture> {
    let mut fixture = Fixture::new().await;
    let config = &mut fixture.config;
    config.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    config.bases.web = Some(WEB.to_owned());
    configure_security_email(config, stub)?;
    config.notifier.security_from = None;
    config.notifier.security_key = None;
    config.notifier.activity_from = Some("activity@act.example.com".into());
    config.notifier.activity_key = Some(Secret::from("activity-key".to_owned()));
    Ok(fixture)
}

async fn answer(request: RequestBuilder, status: StatusCode) -> Value {
    let response = request.send().await.unwrap();
    let actual = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(actual, status, "{body}");
    body
}

async fn problem(request: RequestBuilder, status: StatusCode, code: &str) -> Value {
    let body = answer(request, status).await;
    assert_eq!(body["code"], code);
    body
}

async fn missing(request: RequestBuilder) {
    problem(request, StatusCode::NOT_FOUND, NOT_FOUND).await;
}

async fn done(request: RequestBuilder) {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome":"done"})
    );
}

async fn mail_url(stub: &MailStub, count: usize, email: &str) -> Result<Url> {
    let mails = stub.wait_for_messages(count, MAIL_BUDGET).await?;
    let mail = &mails[count - 1];
    assert_eq!(mail.to.as_deref(), Some(email));
    assert_eq!(
        mail.domain, "act.example.com",
        "confirm links use the activity sender"
    );
    let text = mail.text.as_deref().context("missing email text")?;
    text.split_whitespace()
        .filter_map(|word| Url::parse(word).ok())
        .find(|url| url.query_pairs().any(|(key, _)| key == "code"))
        .context("missing action")
}

fn code(url: &Url) -> String {
    url.query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned()
}

/// The first email states when its link, asked for between `asked_at` and now, stops working.
async fn assert_states_expiry(
    stub: &MailStub,
    asked_at: DateTime<Utc>,
    lifetime: TimeDelta,
) -> Result<()> {
    let mails = stub.wait_for_messages(1, MAIL_BUDGET).await?;
    let text = mails[0].text.as_deref().context("missing email text")?;
    let until = [asked_at, Utc::now()].map(|at| {
        let expiry = at + lifetime;
        expiry
            .format("until %-I:%M %p UTC on %B %-d, %Y")
            .to_string()
    });
    assert!(until.iter().any(|until| text.contains(until)), "{text}");
    Ok(())
}

#[tokio::test]
async fn create_confirm_link_lets_another_address_accept_once() -> Result<()> {
    let stub = MailStub::start().await?;
    let server = ConfirmServer::start(email_fixture(&stub).await?, Vec::new()).await;
    let (account, first) = server.browser("alice", REQUESTER).await;
    let (_, other) = server.browser("other", "other@example.com").await;
    let link = server.issue(INVITED).await;
    let separate = server.issue("another@example.com").await;
    let original = link.code.as_ref().unwrap().expose();
    assert!(
        answer(server.read(original), StatusCode::OK)
            .await
            .get("acceptance")
            .is_none()
    );
    let offer = answer(server.read(original).bearer_auth(&first), StatusCode::OK).await;
    assert_eq!(offer["acceptance"], "confirm_link_required");
    problem(
        server.confirm(link.id).bearer_auth(&first).json(&json!([])),
        StatusCode::BAD_REQUEST,
        "validation.malformed",
    )
    .await;
    let key = Uuid::now_v7().to_string();
    let asked_at = Utc::now();
    for _ in 0..2 {
        done(
            server
                .confirm(link.id)
                .bearer_auth(&first)
                .header("Idempotency-Key", &key),
        )
        .await;
    }
    let confirm = code(&mail_url(&stub, 1, INVITED).await?);
    assert_states_expiry(&stub, asked_at, TimeDelta::hours(24)).await?;
    assert_eq!(
        server.events.0.load(Ordering::Relaxed),
        1,
        "a replay schedules no email"
    );
    missing(server.read(&confirm)).await;
    missing(server.read(&confirm).bearer_auth(&other)).await;
    missing(server.accept(&link, &confirm, &other)).await;
    missing(server.accept(&separate, &confirm, &first)).await;

    let second = second_browser(&server).await;
    assert_confirm_read(&server, &link, account, &confirm, &second).await?;
    assert_confirm_acceptance(&server, &link, &confirm, &second).await;
    check_other_confirm_outcomes(&server, &stub, account, &second).await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn create_confirm_link_email_states_configured_lifetime() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = email_fixture(&stub).await?;
    fixture.config.sign_in.advanced.links.confirm = Some("2h".into());
    let server = ConfirmServer::start(fixture, Vec::new()).await;
    let (_, alice) = server.browser("alice", REQUESTER).await;
    let link = server.issue(INVITED).await;

    let asked_at = Utc::now();
    done(server.confirm(link.id).bearer_auth(&alice)).await;

    assert_states_expiry(&stub, asked_at, TimeDelta::hours(2)).await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn create_confirm_link_sends_nothing_when_address_reaches_daily_limit() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = email_fixture(&stub).await?;
    fixture
        .config
        .sign_in
        .advanced
        .links
        .emails_per_address_per_day = Some(1);
    let server = ConfirmServer::start(fixture, Vec::new()).await;
    let (_, alice) = server.browser("alice", REQUESTER).await;
    let (_, other) = server.browser("other", "other@example.com").await;
    server.browser("holder", "hasaccount@example.com").await;
    let first = server.issue("NoAccount@example.com").await;
    done(server.confirm(first.id).bearer_auth(&alice)).await;
    assert_eq!(server.events.0.load(Ordering::Relaxed), 1);

    // An org renews an address's live link, so only an ended one makes way for a second.
    let by_id = Expr::col(Alias::new("id")).eq(first.id);
    expire(&server, "setup_link", by_id).await?;
    let second = server.issue("noaccount@example.com").await;
    let held = server.issue("hasaccount@example.com").await;
    tokio::join!(
        done(server.confirm(second.id).bearer_auth(&other)),
        done(server.confirm(held.id).bearer_auth(&alice)),
    );
    let scheduled = server.events.0.load(Ordering::Relaxed);
    assert_eq!(scheduled, 2, "only the address under its limit gets one");

    done(server.confirm(held.id).bearer_auth(&other)).await;
    let scheduled = server.events.0.load(Ordering::Relaxed);
    assert_eq!(scheduled, 2, "an account's address stops the same way");
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn create_confirm_link_mails_in_requester_language() -> Result<()> {
    let stub = MailStub::start().await?;
    let server = ConfirmServer::start(email_fixture(&stub).await?, Vec::new()).await;
    let token = sign_up_in(&server, "qaa").await?;
    let link = server.issue(INVITED).await;

    done(server.confirm(link.id).bearer_auth(&token)).await;

    let mails = stub.wait_for_messages(1, MAIL_BUDGET).await?;
    let mail = &mails[0];
    let subject = mail.subject.as_deref().context("missing subject")?;
    assert!(subject.starts_with("[qaa] Confirm joining "), "{subject}");
    let text = mail.text.as_deref().context("missing email text")?;
    for words in [
        "[qaa] Someone signed in to Lorebay",
        "[qaa] Join ",
        "[qaa] Lorebay always sends confirm links.",
    ] {
        assert!(text.contains(words), "{words} in {text}");
    }
    let html = mail.html.as_deref().context("missing email HTML")?;
    assert!(html.contains("lang=\"qaa\""));
    server.stop().await;
    Ok(())
}

/// Signs a new person up from a browser that asks for `language`.
async fn sign_up_in(server: &ConfirmServer, language: &str) -> Result<String> {
    let link = server.issue("newcomer@example.com").await;
    let code = link.code.context("a new link carries its code")?;
    let response = answer(
        server
            .request(Method::POST, "/v1/me/account")
            .header("Accept-Language", language)
            .header("Lorebay-Device", SESSION_DEVICE)
            .header("Lorebay-Client-Address", "192.0.2.2")
            .json(&json!({
                "email":"newcomer@example.com", "name":"Newcomer", "username":"newcomer",
                "password":"test-password", "time_zone":"UTC", "code":code.expose()
            })),
        StatusCode::CREATED,
    )
    .await;
    Ok(response["access_token"]
        .as_str()
        .context("missing access token")?
        .to_owned())
}

async fn second_browser(server: &ConfirmServer) -> String {
    let response = answer(
        server
            .request(Method::POST, "/v1/me/sessions")
            .header("Lorebay-Device", OTHER_DEVICE)
            .header("Lorebay-Client-Address", "192.0.2.3")
            .json(&json!({"method":"password", "login":"alice", "password":"test-password"})),
        StatusCode::CREATED,
    )
    .await;
    response["access_token"].as_str().unwrap().to_owned()
}

async fn assert_confirm_read(
    server: &ConfirmServer,
    link: &SetupLinkGiven,
    account: Uuid,
    confirm: &str,
    second: &str,
) -> Result<()> {
    let view = answer(server.read(confirm).bearer_auth(second), StatusCode::OK).await;
    assert_eq!(view["id"], json!(link.id));
    assert_eq!(view["revision"], link.revision);
    assert_eq!(view["acceptance"], "with_code");
    assert!(view.get("email").is_none());
    let tx = begin_read(server.auth.database.connection()).await?;
    let host_view = read_setup_link_by_confirm_code_in(
        &tx,
        &server.auth,
        server.tenant(),
        account,
        &Secret::from(confirm.to_owned()),
    )
    .await?;
    tx.commit().await?;
    assert_eq!(host_view.id, link.id);
    assert!(!host_view.can_accept_without_code);
    Ok(())
}

async fn assert_confirm_acceptance(
    server: &ConfirmServer,
    link: &SetupLinkGiven,
    confirm: &str,
    second: &str,
) {
    let key = Uuid::now_v7().to_string();
    let accept = || {
        server
            .accept(link, confirm, second)
            .header("Idempotency-Key", &key)
    };
    let joined = answer(accept(), StatusCode::CREATED).await;
    missing(server.accept(link, confirm, second)).await;
    assert_eq!(answer(accept(), StatusCode::CREATED).await, joined);
    missing(server.read(confirm).bearer_auth(second)).await;
}

async fn inbox_ids(server: &ConfirmServer, token: &str) -> BTreeSet<String> {
    let inbox = answer(
        server
            .request(Method::GET, "/v1/namespaces/team/inbox")
            .bearer_auth(token),
        StatusCode::OK,
    )
    .await;
    inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn check_other_confirm_outcomes(
    server: &ConfirmServer,
    stub: &MailStub,
    account: Uuid,
    token: &str,
) -> Result<()> {
    let expired = server.issue("expires@example.com").await;
    done(
        server
            .confirm(expired.id)
            .bearer_auth(token)
            .json(&json!({})),
    )
    .await;
    let expired_code = code(&mail_url(stub, 2, "expires@example.com").await?);
    let before = inbox_ids(server, token).await;
    expire(
        server,
        "setup_link_confirm",
        Expr::col(Alias::new("code_hash")).eq(sha256_hex(&expired_code)),
    )
    .await?;
    missing(server.read(&expired_code).bearer_auth(token)).await;
    missing(server.accept(&expired, &expired_code, token)).await;

    let ended = server.issue("ended@example.com").await;
    done(server.confirm(ended.id).bearer_auth(token)).await;
    let ended_code = code(&mail_url(stub, 3, "ended@example.com").await?);
    assert_eq!(
        inbox_ids(server, token).await,
        before,
        "the confirm is email only"
    );
    let original = ended.code.as_ref().unwrap();
    expire(
        server,
        "setup_link",
        Expr::col(Alias::new("id")).eq(ended.id),
    )
    .await?;
    missing(server.read(&ended_code).bearer_auth(token)).await;
    missing(server.accept(&ended, &ended_code, token)).await;
    problem(
        server.read(original.expose()),
        StatusCode::CONFLICT,
        "setup_link.ended",
    )
    .await;

    assert_sign_up_ends_confirm(server, stub, token).await?;
    assert_noop_confirms(server, account, token).await?;
    assert_eq!(
        server.events.0.load(Ordering::Relaxed),
        4,
        "ineligible links schedule no email"
    );
    Ok(())
}

async fn assert_sign_up_ends_confirm(
    server: &ConfirmServer,
    stub: &MailStub,
    token: &str,
) -> Result<()> {
    let bound = server.issue("newcomer@example.com").await;
    done(server.confirm(bound.id).bearer_auth(token)).await;
    let bound_code = code(&mail_url(stub, 4, "newcomer@example.com").await?);
    let original = bound.code.as_ref().unwrap().expose();
    let signed_out = answer(server.read(original), StatusCode::OK).await;
    let signed_up = answer(
        server
            .request(Method::POST, "/v1/me/account")
            .header("Lorebay-Device", SESSION_DEVICE)
            .header("Lorebay-Client-Address", "192.0.2.2")
            .json(&json!({
                "email":"newcomer@example.com", "name":"Newcomer", "username":"newcomer",
                "password":"test-password", "time_zone":"UTC", "code":original
            })),
        StatusCode::CREATED,
    )
    .await;
    let signed_up_token = signed_up["access_token"].as_str().unwrap();
    let offer = answer(
        server.read(original).bearer_auth(signed_up_token),
        StatusCode::OK,
    )
    .await;
    assert_eq!(offer["acceptance"], "without_code");
    let profile = answer(
        server
            .request(Method::GET, "/v1/me/profile")
            .bearer_auth(signed_up_token),
        StatusCode::OK,
    )
    .await;
    AccountInbound::new(server.auth.clone())
        .change_account_email(
            Uuid::parse_str(profile["id"].as_str().context("missing account id")?)?,
            "new-address@example.com",
            DateTime::<Utc>::from(server.auth.clock.now()),
        )
        .await?;
    missing(server.read(original).bearer_auth(signed_up_token)).await;
    assert_eq!(
        answer(server.read(original), StatusCode::OK).await,
        signed_out
    );
    missing(server.read(original).bearer_auth(token)).await;
    missing(server.read(&bound_code).bearer_auth(token)).await;
    missing(server.accept(&bound, &bound_code, token)).await;
    Ok(())
}

async fn assert_noop_confirms(server: &ConfirmServer, account: Uuid, token: &str) -> Result<()> {
    AccountInbound::new(server.auth.clone())
        .change_account_email(
            account,
            REQUESTER,
            DateTime::<Utc>::from(server.auth.clock.now()),
        )
        .await?;
    let matching = server.issue(REQUESTER).await;
    let key = Uuid::now_v7().to_string();
    let request = || {
        server
            .confirm(matching.id)
            .bearer_auth(token)
            .header("Idempotency-Key", &key)
    };
    done(request()).await;
    AccountInbound::new(server.auth.clone())
        .change_account_email(
            account,
            "changed@example.com",
            DateTime::<Utc>::from(server.auth.clock.now()),
        )
        .await?;
    done(request()).await;
    done(server.confirm(Uuid::now_v7()).bearer_auth(token)).await;
    Ok(())
}

async fn expire(server: &ConfirmServer, table: &str, filter: SimpleExpr) -> Result<()> {
    let expiry = DateTime::<Utc>::from(server.auth.clock.now() - Duration::from_secs(60));
    let query = Query::update()
        .table(Alias::new(table))
        .value(Alias::new("expires_at"), expiry.fixed_offset())
        .and_where(filter)
        .to_owned();
    let updated = server
        .auth
        .database
        .write(async |tx| tx.execute(&query).await)
        .await?;
    assert_eq!(updated.rows_affected(), 1);
    Ok(())
}

async fn team_mcp_address(server: &ConfirmServer, browser: &str) -> Result<String> {
    let team: Value = server
        .request(Method::GET, "/v1/namespaces/team")
        .bearer_auth(browser)
        .send()
        .await?
        .json()
        .await?;
    Ok(format!(
        "http://127.0.0.1:8080/mcp/team/{}",
        team["id"].as_str().context("missing team id")?
    ))
}

#[tokio::test]
async fn create_confirm_link_returns_feature_unsupported_when_no_notifier_offers_email()
-> Result<()> {
    let stub = MailStub::start().await?;
    for security_only in [false, true] {
        let mut fixture = Fixture::new().await;
        if security_only {
            configure_security_email(&mut fixture.config, &stub)?;
        }
        let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
        fixture.config.users_file = Some(users);
        let server = ConfirmServer::start(fixture, Vec::new()).await;
        let internal = server.addresses.1;
        let public = server.addresses.0.unwrap();
        let browser = browser_session(internal, "alice").await;
        let cli = network_cli_credentials(public, internal, "http://127.0.0.1:8080/api").await;
        let mcp_address = team_mcp_address(&server, &browser).await?;
        let agent = oauth_agent_connection(
            (public, internal),
            &browser,
            &json!({"mcp_address": mcp_address}),
            "Confirm example",
        )
        .await;
        let path = confirm_path(Uuid::now_v7());
        for method in [Method::POST, Method::GET] {
            let request = server
                .request(method, &path)
                .bearer_auth(&browser)
                .header("Idempotency-Key", "invalid")
                .body("{");
            let body = problem(
                request,
                StatusCode::NOT_IMPLEMENTED,
                "server.feature_unsupported",
            )
            .await;
            assert_eq!(body["detail"], "This Lorebay server doesn't support email.");
            assert!(body.get("exit_code").is_none());
        }
        for (bearer, status, expected) in [
            ("bad", StatusCode::UNAUTHORIZED, "auth.unauthorized"),
            (
                cli["access_token"].as_str().unwrap(),
                StatusCode::FORBIDDEN,
                "caller.browser_only",
            ),
            (&agent, StatusCode::FORBIDDEN, "caller.browser_only"),
        ] {
            let body = problem(
                server.request(Method::POST, &path).bearer_auth(bearer),
                status,
                expected,
            )
            .await;
            assert!(body.get("exit_code").is_none());
        }
        server.stop().await;
    }
    Ok(())
}

struct InvitePage(bool);

impl ConfirmLinkPage for InvitePage {
    fn confirm_link_page<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        link: Uuid,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move { Ok(self.0.then(|| format!("/invitations/{link}"))) })
    }
}

#[tokio::test]
async fn create_confirm_link_opens_host_page_when_route_provides_one() -> Result<()> {
    for registered in [Some(true), Some(false), None] {
        let stub = MailStub::start().await?;
        let routes = registered
            .into_iter()
            .map(|provides| {
                HostRoute::builder()
                    .listener(Listener::Internal)
                    .path("/invitations")
                    .router(Router::new())
                    .confirm_link_page(Some(
                        Arc::new(InvitePage(provides)) as Arc<dyn ConfirmLinkPage>
                    ))
                    .build()
            })
            .collect();
        let mut fixture = email_fixture(&stub).await?;
        if registered.is_none() {
            fixture.config.bases.web = None;
        }
        let server = ConfirmServer::start(fixture, routes).await;
        let (_, browser) = server.browser("alice", REQUESTER).await;
        let link = server.issue(INVITED).await;
        done(server.confirm(link.id).bearer_auth(&browser)).await;
        let url = mail_url(&stub, 1, INVITED).await?;
        let (base, page) = match registered {
            Some(true) => (WEB, format!("/invitations/{}", link.id)),
            Some(false) => (WEB, "/sign-in/setup".to_owned()),
            None => ("http://127.0.0.1:8080", "/sign-in/setup".to_owned()),
        };
        assert_eq!(
            url.as_str().split_once('?').unwrap().0,
            format!("{base}{page}")
        );
        assert_eq!(url.query_pairs().count(), 1);
        assert_eq!(
            answer(
                server.read(&code(&url)).bearer_auth(&browser),
                StatusCode::OK
            )
            .await["id"],
            json!(link.id)
        );
        server.stop().await;
    }
    Ok(())
}
