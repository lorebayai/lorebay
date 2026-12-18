use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, StreamExt};
use lorebay_core::{Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_notifications::purge_functions as notification_purge_functions;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
    purge_functions as storage_purge_functions,
};
use lorebay_testkit::{MailStub, RecordedMail};
use reqwest::{Method, StatusCode};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    Directory, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem, create_space,
    login, request,
};

#[tokio::test]
async fn get_inbox_counts_answers_browser_session() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let cfg = |config: &mut Value| {
        config["release"]["inbox"] = json!(true);
        config["identity"]["sign_up"] = json!("open");
    };
    let server = Server::configured_with_users(&users, cfg).await;
    let discovery: Value = server.get("/v1/discovery").await.json().await.unwrap();
    assert_eq!(discovery["capabilities"]["notifier_channels"], json!([]));

    let device = URL_SAFE_NO_PAD.encode([1_u8; 32]);
    let mut sessions = Vec::new();
    for username in [TEST_USERNAME, "bob"] {
        let body = json!({"method": "password", "login": username, "password": TEST_PASSWORD});
        let response = server
            .create_session("127.0.0.1", Some(&device), None, body)
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        sessions.push(response.json::<Value>().await.unwrap());
    }
    let access = sessions[0]["access_token"].as_str().unwrap();
    for namespace in ["team", TEST_USERNAME] {
        wait_for_unread(&server, access, namespace, 1)
            .await
            .unwrap();
    }
    let bob = sessions[1]["access_token"].as_str().unwrap();
    wait_for_unread(&server, bob, "team", 1).await.unwrap();
    let alice = login(&server, TEST_USERNAME).await;

    let server = check_inbox_restart_and_erase(server, &users, cfg, &alice, bob)
        .await
        .unwrap();

    let document: Value = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(document["paths"]["/v1/namespaces/{namespace}/inbox/counts"]["get"].is_object());
    assert_inbox_caller_boundaries(&server, access, bob).await;
    assert_inbox_release_gate(server, access).await;
}

async fn check_inbox_restart_and_erase(
    server: Server,
    users: &[(&str, &str)],
    cfg: impl Fn(&mut Value) + Clone + Send + Sync + 'static,
    alice: &Value,
    bob: &str,
) -> Result<Server> {
    let first = create_space(&server, alice, "Team updates").await;
    let first_id = Uuid::parse_str(first["id"].as_str().context("space id")?)?;
    add_member(
        &server,
        alice,
        first["slug"].as_str().context("slug")?,
        "bob",
    )
    .await?;
    wait_for_unread(&server, bob, "team", 2).await?;
    let team_id = team_tenant_id(&server, alice).await?;

    let server =
        Server::restart_with_users_configured(server.stop().await, users, cfg.clone()).await;
    sleep(Duration::from_millis(250)).await;
    assert_eq!(unread_count(&server, bob, "team").await?, 2);

    // Emit a new event after restart to confirm consumer resumption without duplicates.
    let second = create_space(&server, alice, "After restart").await;
    add_member(
        &server,
        alice,
        second["slug"].as_str().context("slug")?,
        "bob",
    )
    .await?;
    wait_for_unread(&server, bob, "team", 3).await?;
    sleep(Duration::from_millis(150)).await;
    assert_eq!(unread_count(&server, bob, "team").await?, 3);

    let dir = server.stop().await;
    erase_space(&dir, team_id, first_id).await?;
    let server = Server::restart_with_users_configured(dir, users, cfg).await;
    wait_for_unread(&server, bob, "team", 2).await?;
    Ok(server)
}

async fn assert_inbox_caller_boundaries(server: &Server, access: &str, bob: &str) {
    let path = "/api/v1/namespaces/team/inbox/counts";
    assert_problem(
        server
            .json(Method::GET, path, Value::Null, Some(access))
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let response = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{TEST_USERNAME}/inbox/counts"),
            "127.0.0.1",
        )
        .bearer_auth(bob)
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_inbox_nonbrowser_callers(server).await;
}

async fn assert_inbox_nonbrowser_callers(server: &Server) {
    let cli = server.tokens().await;
    let agent = server.authorize_agent("counts-agent").await;
    for (tokens, code) in [
        (cli, "caller.browser_only"),
        (agent.tokens, "caller.person_only"),
    ] {
        let access = tokens["access_token"].as_str().unwrap();
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(access)
            .send()
            .await
            .unwrap();
        let problem = assert_problem(response, StatusCode::FORBIDDEN, code).await;
        if code == "caller.browser_only" {
            assert_eq!(
                problem["detail"],
                format!(
                    "This runs only in a browser signed in to {}.",
                    server.public_url
                )
            );
        }
        let response = server
            .json(
                Method::GET,
                "/api/v1/namespaces/team/inbox/counts",
                Value::Null,
                Some(access),
            )
            .await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}

async fn assert_inbox_release_gate(server: Server, access: &str) {
    let server = Server::restart(server.stop().await).await;
    for (bearer, status, code) in [
        (
            access,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        ),
        ("bad", StatusCode::UNAUTHORIZED, "auth.unauthorized"),
    ] {
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(bearer)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let problem = response.json::<Value>().await.unwrap();
        assert_eq!(problem["code"], code);
        if status == StatusCode::NOT_IMPLEMENTED {
            assert_eq!(problem["exit_code"], 7);
        }
    }
    server.stop().await;
}

const POLL: Duration = Duration::from_millis(25);
struct NoopBus;
impl LiveBus for NoopBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: false,
        }
    }
    fn publish<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn drain<'a>(&'a self, _: &'a Database, _: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn announce(&self, _: Presence) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        Box::pin(async { Ok(stream::pending().boxed()) })
    }
}

#[tokio::test]
async fn mailgun_delivers_updates_security_notice_digest_cadence_and_deleted_settings() -> Result<()>
{
    let (issuer, stub) = (TestIssuer::start().await?, MailStub::start().await?);
    let (stub_url, iss) = (stub.base_url()?, issuer.settings());
    let server = Server::configured(|c| mailgun_cfg(c, &iss, &stub_url, Some("3s"))).await;
    let disc: Value = server.get("/v1/discovery").await.json().await?;
    assert_eq!(disc["capabilities"]["notifier_channels"], json!(["email"]));

    let alice = login(&server, TEST_USERNAME).await;
    let (bob_id, jwt) = setup_hosted_bob(&server, &issuer, &stub).await?;
    let team_unread = unread_count(&server, &jwt, "team").await?;

    let server = send_digest_period(
        server,
        &alice,
        &jwt,
        ("Digest updates", team_unread + 1),
        (&iss, &stub),
    )
    .await?;
    let server = send_digest_period(
        server,
        &alice,
        &jwt,
        ("Period two", team_unread + 2),
        (&iss, &stub),
    )
    .await?;

    set_zone(&server, &jwt, "Europe/Berlin").await?;
    let dir = server.stop().await;
    delete_digest_setting(&dir, bob_id).await?;
    let server =
        Server::restart_configured(dir, |c| mailgun_cfg(c, &iss, &stub_url, Some("3s"))).await;
    let server = send_digest_period(
        server,
        &alice,
        &jwt,
        ("After reset", team_unread + 3),
        (&iss, &stub),
    )
    .await?;
    server.stop().await;
    Ok(())
}

async fn setup_hosted_bob(
    server: &Server,
    issuer: &TestIssuer,
    stub: &MailStub,
) -> Result<(Uuid, String)> {
    let claims =
        json!({"sub": "bob-mailgun-sub", "email": "bob@example.com", "email_verified": true});
    let jwt = issuer.sign(&claims)?;
    hosted_device(server, &jwt, 1).await?;
    let prof: Value = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(&jwt)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let bob_raw = prof["id"].as_str().context("bob profile id")?;
    let bob_id = Uuid::parse_str(bob_raw)?;
    link_org(server, bob_raw, "bob", "member").await?;

    hosted_device(server, &issuer.sign(&claims)?, 2).await?;
    let sec = wait_for_mail(stub, 0, "sec.example.com", "bob@example.com", |m| {
        m.subject
            .as_deref()
            .is_some_and(|s| s.contains("New sign-in"))
    })
    .await?;
    assert!(!sec.text.as_deref().unwrap_or_default().is_empty());
    assert!(!sec.html.as_deref().unwrap_or_default().is_empty());
    assert!(!sec.fields.contains_key("h:List-Unsubscribe"));
    Ok((bob_id, jwt))
}

async fn send_digest_period(
    server: Server,
    alice: &Value,
    bob_jwt: &str,
    step: (&str, u64),
    env: (&Value, &MailStub),
) -> Result<Server> {
    let ((name, expected_unread), (iss, stub)) = (step, env);
    let url = stub.base_url()?;
    let sp = create_space(&server, alice, name).await;
    add_member(
        &server,
        alice,
        sp["slug"].as_str().context("sp slug")?,
        "bob",
    )
    .await?;
    wait_for_unread(&server, bob_jwt, "team", expected_unread).await?;
    let before = stub.messages().len();
    sleep(Duration::from_millis(3100)).await;
    let srv = Server::restart_configured(server.stop().await, |c| {
        mailgun_cfg(c, iss, &url, Some("3s"))
    })
    .await;
    let team_mail = wait_for_mail(stub, before, "act.example.com", "bob@example.com", |m| {
        mail_contains(m, name)
    })
    .await?;
    assert_digest_mail(&team_mail, name);
    sleep(Duration::from_millis(200)).await;
    let sent: Vec<_> = stub
        .messages()
        .into_iter()
        .skip(before)
        .filter(|m| m.domain == "act.example.com" && mail_contains(m, name))
        .collect();
    ensure!(
        sent.len() == 1,
        "expected 1 digest for {name}, got {}",
        sent.len()
    );
    Ok(srv)
}

fn mail_contains(mail: &RecordedMail, needle: &str) -> bool {
    mail.text.as_deref().is_some_and(|t| t.contains(needle))
        && mail.html.as_deref().is_some_and(|h| h.contains(needle))
}

fn assert_digest_mail(mail: &RecordedMail, expected: &str) {
    assert!(
        mail.subject
            .as_deref()
            .is_some_and(|s| s.to_ascii_lowercase().contains("digest"))
    );
    assert!(mail_contains(mail, expected));
    assert!(
        mail.fields
            .get("h:List-Unsubscribe")
            .is_some_and(|v| v.contains("/web/email-unsubscribes?token="))
    );
    assert_eq!(
        mail.fields
            .get("h:List-Unsubscribe-Post")
            .map(String::as_str),
        Some("List-Unsubscribe=One-Click")
    );
}

fn mailgun_cfg(c: &mut Value, iss: &Value, stub_url: &Url, digest: Option<&str>) {
    c["release"]["inbox"] = json!(true);
    c["release"]["web_api"] = json!(true);
    c["release"]["profile"] = json!(true);
    c["identity"]["sign_up"] = json!("open");
    c["identity"]["issuers"] = json!([iss]);
    c["bases"]["web"] = json!("https://lorebay.example.com");
    c["notifications"]["unsubscribe_keys"] = json!({"1": URL_SAFE_NO_PAD.encode([7_u8; 32])});
    if let Some(d) = digest {
        c["timers"]["digest"] = json!(d);
    }
    c["notifier"] = json!({"adapter": "mailgun", "security_from": "sec@sec.example.com", "security_key": "sec-k", "activity_from": "act@act.example.com", "activity_key": "act-k", "transactional_from": "txn@txn.example.com", "transactional_key": "txn-k", "mailgun_api_url": stub_url.as_str()});
}

async fn add_member(server: &Server, owner: &Value, space: &str, person: &str) -> Result<()> {
    let path = format!("/v1/namespaces/team/spaces/{space}/members");
    let r = request(
        server,
        owner,
        Method::POST,
        &path,
        json!({"person": person, "role": "contributor"}),
    )
    .await;
    ensure!(
        r.status() == StatusCode::CREATED,
        "add member failed: {}",
        r.text().await?
    );
    Ok(())
}

async fn hosted_device(server: &Server, tok: &str, dev: u8) -> Result<()> {
    let r = server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", URL_SAFE_NO_PAD.encode([dev; 32]))
        .bearer_auth(tok)
        .json(&json!({"method": "hosted"}))
        .send()
        .await?;
    ensure!(
        r.status().is_success(),
        "hosted session failed: {} {}",
        r.status(),
        r.text().await?
    );
    Ok(())
}

async fn set_zone(server: &Server, bearer: &str, zone: &str) -> Result<()> {
    let r = server
        .internal(Method::PATCH, "/v1/me/profile", "127.0.0.1")
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .bearer_auth(bearer)
        .json(&json!({"time_zone": zone}))
        .send()
        .await?;
    ensure!(
        r.status() == StatusCode::OK,
        "patch profile failed: {}",
        r.text().await?
    );
    Ok(())
}

async fn team_tenant_id(server: &Server, owner: &Value) -> Result<Uuid> {
    let r = request(
        server,
        owner,
        Method::GET,
        "/v1/namespaces/team",
        Value::Null,
    )
    .await;
    ensure!(
        r.status() == StatusCode::OK,
        "get namespace failed: {} {}",
        r.status(),
        r.text().await?
    );
    let body: Value = r.json().await?;
    Ok(Uuid::parse_str(
        body["id"].as_str().context("missing namespace id")?,
    )?)
}

async fn unread_count(server: &Server, bearer: &str, ns: &str) -> Result<u64> {
    let path = format!("/v1/namespaces/{ns}/inbox/counts");
    let r = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await?;
    ensure!(
        r.status() == StatusCode::OK,
        "inbox counts status {}",
        r.status()
    );
    r.json::<Value>().await?["unread"]
        .as_u64()
        .context("missing unread count")
}

async fn wait_for_unread(server: &Server, bearer: &str, ns: &str, expected: u64) -> Result<()> {
    timeout(TEST_TIMEOUT, async {
        while unread_count(server, bearer, ns).await? != expected {
            sleep(POLL).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await?
}

async fn wait_for_mail(
    stub: &MailStub,
    start: usize,
    domain: &str,
    to: &str,
    pred: impl Fn(&RecordedMail) -> bool,
) -> Result<RecordedMail> {
    timeout(TEST_TIMEOUT, async {
        loop {
            if let Some(found) = stub
                .messages()
                .into_iter()
                .skip(start)
                .find(|m| m.domain == domain && m.to.as_deref() == Some(to) && pred(m))
            {
                return Ok::<_, anyhow::Error>(found);
            }
            sleep(POLL).await;
        }
    })
    .await?
}

async fn erase_space(dir: &Directory, tid: Uuid, sid: Uuid) -> Result<()> {
    let fallback = format!(
        "sqlite:{}",
        dir.path().join("data/lorebay.sqlite3").display()
    );
    let url = dir.database_url().unwrap_or(fallback);
    let db = Database::connect(&DatabaseOptions::from_url(url.into())?).await?;
    let funcs = [
        storage_purge_functions(),
        notification_purge_functions(Arc::new(NoopBus)),
    ]
    .concat();
    let reg = ErasureRegistry::new(funcs, Vec::new())?;
    let scope = Scope::builder().kind(ScopeKind::Space).id(sid).build();
    let er = Erasure::builder()
        .scope(scope)
        .tenant_id(Some(tid))
        .space_id(Some(sid))
        .cause(ErasureCause::Deletion)
        .class(PurgeClass::Hour)
        .build();
    let tx = db.begin_write().await?;
    erase(&tx, &reg, &[er], &ErasureParts::new()).await?;
    db.commit_write(tx).await?;
    db.connection().clone().close().await?;
    Ok(())
}

async fn delete_digest_setting(dir: &Directory, acc: Uuid) -> Result<()> {
    let db = dir.open_database().await;
    let mut q = Query::delete();
    q.from_table(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(acc));
    db.execute(&q).await?;
    db.close().await?;
    Ok(())
}
