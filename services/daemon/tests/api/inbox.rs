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
    Directory, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem, call,
    create_space, list_page, login, request,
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

    let (server, second) = check_inbox_restart_and_erase(server, &users, cfg, &alice, bob)
        .await
        .unwrap();

    assert_inbox_openapi(&server).await;
    assert_inbox_list_and_show(&server, &alice, access, bob, &second)
        .await
        .unwrap();
    assert_inbox_caller_boundaries(&server, access, bob).await;
    assert_inbox_release_gate(server, access).await;
}

async fn assert_inbox_openapi(server: &Server) {
    let document: Value = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    for path in [
        "/v1/namespaces/{namespace}/inbox/counts",
        "/v1/namespaces/{namespace}/inbox",
        "/v1/namespaces/{namespace}/inbox/{update}",
    ] {
        assert!(document["paths"][path]["get"].is_object());
    }
    let public_doc: Value = server
        .get("/api/v1/openapi.json")
        .await
        .json()
        .await
        .unwrap();
    assert!(public_doc["paths"]["/v1/namespaces/{namespace}/inbox"]["get"].is_object());
    assert!(public_doc["paths"]["/v1/namespaces/{namespace}/inbox/{update}"]["get"].is_object());
    assert!(
        public_doc["paths"]
            .get("/v1/namespaces/{namespace}/inbox/counts")
            .is_none()
    );
}

async fn check_inbox_restart_and_erase(
    server: Server,
    users: &[(&str, &str)],
    cfg: impl Fn(&mut Value) + Clone + Send + Sync + 'static,
    alice: &Value,
    bob: &str,
) -> Result<(Server, Value)> {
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
    Ok((server, second))
}

async fn assert_inbox_list_and_show(
    server: &Server,
    alice: &Value,
    access: &str,
    bob: &str,
    second: &Value,
) -> Result<()> {
    // Filtering, order, after-by-code/position, arrival between pages, and show leaves unread.
    let newest = get_inbox(server, bob, "/v1/namespaces/team/inbox?limit=1").await?;
    assert_eq!(newest["total"], 2);
    assert_eq!(newest["items"].as_array().map(Vec::len), Some(1));
    let first_id = newest["items"][0]["id"].as_str().context("first id")?;
    let first_pos = newest["items"][0]["position"].as_str().context("pos")?;
    let cursor = newest["next_cursor"].as_str().context("next_cursor")?;
    let oldest = get_inbox(server, bob, "/v1/namespaces/team/inbox?order=oldest").await?;
    assert_eq!(oldest["items"].as_array().map(Vec::len), Some(2));
    assert_ne!(oldest["items"][0]["id"], first_id);

    let after_code = get_inbox(
        server,
        bob,
        &format!("/v1/namespaces/team/inbox?after={first_id}"),
    )
    .await?;
    let after_pos = get_inbox(
        server,
        bob,
        &format!("/v1/namespaces/team/inbox?after={first_pos}"),
    )
    .await?;
    assert_eq!(after_code["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(after_code["items"][0]["id"], after_pos["items"][0]["id"]);
    assert_eq!(after_code["items"][0]["id"], oldest["items"][0]["id"]);

    let spaces_only = get_inbox(
        server,
        bob,
        "/v1/namespaces/team/inbox?kind=people_and_spaces&unread=true",
    )
    .await?;
    assert_eq!(spaces_only["items"].as_array().map(Vec::len), Some(2));
    let tasks_only = get_inbox(
        server,
        bob,
        "/v1/namespaces/team/inbox?kind=results_and_tasks",
    )
    .await?;
    assert_eq!(tasks_only["items"].as_array().map(Vec::len), Some(0));

    assert_inbox_arrival_and_show(
        server,
        alice,
        bob,
        (first_id, cursor),
        oldest["items"][0]["id"].clone(),
    )
    .await?;

    // Live task record appears for sponsor on show without marking read.
    assert_live_task_and_isolation(server, alice, access, bob, second).await
}

async fn assert_inbox_arrival_and_show(
    server: &Server,
    alice: &Value,
    bob: &str,
    (first_id, cursor): (&str, &str),
    expected_second: Value,
) -> Result<()> {
    let arrived = create_space(server, alice, "Arrival between pages").await;
    add_member(
        server,
        alice,
        arrived["slug"].as_str().context("slug")?,
        "bob",
    )
    .await?;
    wait_for_unread(server, bob, "team", 3).await?;
    let page2 = get_inbox(
        server,
        bob,
        &format!("/v1/namespaces/team/inbox?limit=1&cursor={cursor}"),
    )
    .await?;
    assert_eq!(page2["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page2["items"][0]["id"], expected_second);
    assert_eq!(page2["next_cursor"], Value::Null);

    let shown = get_inbox(
        server,
        bob,
        &format!("/v1/namespaces/team/inbox/{first_id}"),
    )
    .await?;
    assert_eq!(shown["not_me"], Value::Null);
    assert_eq!(shown["not_me_command"], Value::Null);
    ensure!(unread_count(server, bob, "team").await? == 3);
    Ok(())
}

async fn assert_live_task_and_isolation(
    server: &Server,
    alice: &Value,
    access: &str,
    bob: &str,
    second: &Value,
) -> Result<()> {
    let agent = server.authorize_agent("inbox-live-agent").await;
    let prompt = list_page(
        server,
        alice,
        &format!(
            "/v1/namespaces/team/spaces/{}/join-prompt",
            second["slug"].as_str().context("slug")?
        ),
        &[("tool", "other")],
    )
    .await;
    let joined = call(
        server,
        &agent.tokens,
        "join_space",
        json!({"name": "inbox-live-agent", "code": prompt["join_code"]}),
    )
    .await;
    ensure!(joined["join"] == "joined", "agent join: {joined}");
    let task = call(
        server,
        &agent.tokens,
        "start_task",
        json!({"space_id": second["id"], "title": "Live sprint"}),
    )
    .await;
    call(
        server,
        &agent.tokens,
        "finish_task",
        json!({"task_id": task["task_id"], "state": "done", "result": {"headline": "Sprint finished"}}),
    )
    .await;
    let task_page = wait_for_inbox_item(
        server,
        access,
        "/v1/namespaces/team/inbox?kind=results_and_tasks",
    )
    .await?;
    let task_code = task_page["items"][0]["id"]
        .as_str()
        .context("task update code")?;
    let task_detail = get_inbox(
        server,
        access,
        &format!("/v1/namespaces/team/inbox/{task_code}"),
    )
    .await?;
    assert_live_task_record(&task_detail, &task, second)?;
    assert_cli_and_errors(server, bob, task_code).await
}

fn assert_live_task_record(task_detail: &Value, task: &Value, second: &Value) -> Result<()> {
    let task_key = task["key"].as_str().context("task key")?;
    let second_slug = second["slug"].as_str().context("second slug")?;
    assert_eq!(task_detail["records"][0]["kind"], "task");
    assert_eq!(task_detail["records"][0]["key"], task_key);
    assert_eq!(task_detail["records"][0]["title"], "Live sprint");
    assert_eq!(task_detail["records"][0]["state"], "Done");
    assert_eq!(
        task_detail["records"][0]["read_command"],
        format!("lorebay task show {task_key} --space team/{second_slug}")
    );
    assert!(task_detail["records"][0]["id"].is_string());
    Ok(())
}

async fn assert_cli_and_errors(server: &Server, bob: &str, task_code: &str) -> Result<()> {
    // CLI omits `read` on both listeners, refuses `unread`, and stays isolated by tenant/account.
    let cli = server.tokens().await;
    let cli_token = cli["access_token"].as_str().context("cli token")?;
    for (pub_req, path) in [
        (false, "/v1/namespaces/team/inbox"),
        (true, "/api/v1/namespaces/team/inbox"),
    ] {
        let res = if pub_req {
            server
                .json(Method::GET, path, Value::Null, Some(cli_token))
                .await
        } else {
            server
                .internal(Method::GET, path, "127.0.0.1")
                .bearer_auth(cli_token)
                .send()
                .await?
        };
        assert_eq!(res.status(), StatusCode::OK);
        let body: Value = res.json().await?;
        assert!(body["items"][0].get("read").is_none());
    }
    let denied_unread = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/inbox?unread=true",
            Value::Null,
            Some(cli_token),
        )
        .await;
    assert_problem(denied_unread, StatusCode::FORBIDDEN, "caller.browser_only").await;

    assert_inbox_error_matrix(server, bob, cli_token, task_code).await
}

async fn assert_inbox_error_matrix(
    server: &Server,
    bob: &str,
    cli_token: &str,
    task_code: &str,
) -> Result<()> {
    for (path, status, code) in [
        (
            "/api/v1/namespaces/team/inbox/counts",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            "/api/v1/namespaces/team/inbox/mark-read",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            "/v1/namespaces/team/inbox?kind=bogus",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/v1/namespaces/team/inbox?after=nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/v1/namespaces/team/inbox/nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/v1/namespaces/team/inbox/up_zzzz",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            "/v1/namespaces/team/inbox?space=missing",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
    ] {
        let res = if path.starts_with("/api/") {
            server
                .json(Method::GET, path, Value::Null, Some(cli_token))
                .await
        } else {
            server
                .internal(Method::GET, path, "127.0.0.1")
                .bearer_auth(bob)
                .send()
                .await?
        };
        assert_problem(res, status, code).await;
    }
    assert_inbox_tenant_isolation(server, bob, task_code).await
}

async fn assert_inbox_tenant_isolation(server: &Server, bob: &str, task_code: &str) -> Result<()> {
    for path in [
        format!("/v1/namespaces/{TEST_USERNAME}/inbox"),
        format!("/v1/namespaces/team/inbox/{task_code}"),
    ] {
        let res = server
            .internal(Method::GET, &path, "127.0.0.1")
            .bearer_auth(bob)
            .send()
            .await?;
        assert_problem(res, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    Ok(())
}

async fn get_inbox(server: &Server, bearer: &str, path: &str) -> Result<Value> {
    let res = server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::OK,
        "inbox {path}: {}",
        res.status()
    );
    Ok(res.json::<Value>().await?)
}

async fn wait_for_inbox_item(server: &Server, bearer: &str, path: &str) -> Result<Value> {
    timeout(TEST_TIMEOUT, async {
        loop {
            let page = get_inbox(server, bearer, path).await?;
            if page["items"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
            {
                return Ok::<_, anyhow::Error>(page);
            }
            sleep(POLL).await;
        }
    })
    .await
    .with_context(|| format!("inbox item timeout {path}"))?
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
    let cli = server.tokens().await;
    let cli_token = cli["access_token"].as_str().unwrap();
    for (bearer, status, code) in [
        (
            access,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        ),
        ("bad", StatusCode::UNAUTHORIZED, "auth.unauthorized"),
    ] {
        for path in [
            "/v1/namespaces/team/inbox/counts",
            "/v1/namespaces/team/inbox",
            "/v1/namespaces/team/inbox/up_7k2m",
        ] {
            let response = server
                .internal(Method::GET, path, "127.0.0.1")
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
    }
    let pub_list = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/inbox",
            Value::Null,
            Some(cli_token),
        )
        .await;
    assert_problem(
        pub_list,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    for path in [
        "/api/v1/namespaces/team/inbox/counts",
        "/api/v1/namespaces/team/inbox/mark-read",
    ] {
        let res = server
            .json(Method::GET, path, Value::Null, Some(cli_token))
            .await;
        assert_problem(res, StatusCode::NOT_FOUND, "not_found.generic").await;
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
    let server = Server::configured(|c| mailgun_cfg(c, &iss, &stub_url, Some("2s"))).await;
    let disc: Value = server.get("/v1/discovery").await.json().await?;
    assert_eq!(disc["capabilities"]["notifier_channels"], json!(["email"]));

    let alice = login(&server, TEST_USERNAME).await;
    let (bob_id, jwt) = setup_hosted_bob(&server, &issuer, &stub).await?;
    let team_unread = unread_count(&server, &jwt, "team").await?;

    send_digest_period(
        &server,
        &alice,
        &jwt,
        ("Digest updates", team_unread + 1),
        &stub,
    )
    .await?;
    send_digest_period(
        &server,
        &alice,
        &jwt,
        ("Period two", team_unread + 2),
        &stub,
    )
    .await?;

    set_zone(&server, &jwt, "Europe/Berlin").await?;
    let dir = server.stop().await;
    delete_digest_setting(&dir, bob_id).await?;
    let server =
        Server::restart_configured(dir, |c| mailgun_cfg(c, &iss, &stub_url, Some("2s"))).await;
    send_digest_period(
        &server,
        &alice,
        &jwt,
        ("After reset", team_unread + 3),
        &stub,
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
    server: &Server,
    alice: &Value,
    bob_jwt: &str,
    step: (&str, u64),
    stub: &MailStub,
) -> Result<()> {
    let (name, expected_unread) = step;
    let before = stub.messages().len();
    let sp = create_space(server, alice, name).await;
    add_member(
        server,
        alice,
        sp["slug"].as_str().context("sp slug")?,
        "bob",
    )
    .await?;
    wait_for_unread(server, bob_jwt, "team", expected_unread).await?;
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
    Ok(())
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
    .await
    .with_context(|| format!("unread timeout waiting ns={ns} expected={expected}"))?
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
                return found;
            }
            sleep(POLL).await;
        }
    })
    .await
    .with_context(|| format!("mail timeout domain={domain} to={to}"))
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
