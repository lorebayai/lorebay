use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{TimeDelta, Utc};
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

use crate::accounts::database_accounts::{join_ren, restart_on_database_accounts};
use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    Directory, REDIRECT_URI, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    call, create_space, decode_claims, exchange_client_with, join_agent_in_space, list_page, login,
    request, two_people,
};

const DELIVERY_WAIT_TIMEOUT: Duration = Duration::from_secs(60);

#[tokio::test]
async fn get_inbox_counts_answers_browser_session() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = two_people().await;
    let discovery: Value = server.get("/v1/discovery").await.json().await.unwrap();
    assert_eq!(discovery["capabilities"]["notifier_channels"], json!([]));
    let surfaces = discovery["surfaces"].as_array().unwrap();
    for surface in ["inbox", "notifications", "unsubscribe"] {
        assert!(
            surfaces.contains(&json!(surface)),
            "{surface}: {surfaces:?}"
        );
    }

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
    let bob = sessions[1]["access_token"].as_str().unwrap();
    // The users file raises no notice, so each gives the other a first update.
    welcome(&server, access, "welcome-bob", "bob").await;
    welcome(&server, bob, "welcome-alice", TEST_USERNAME).await;
    for bearer in [access, bob] {
        wait_for_unread(&server, bearer, "team", 1).await.unwrap();
    }
    let alice = login(&server, TEST_USERNAME).await;

    let (server, second) = check_inbox_restart_and_erase(server, &users, &alice, bob)
        .await
        .unwrap();

    assert_inbox_openapi(&server).await;
    assert_inbox_list_and_show(&server, &alice, access, bob, &second)
        .await
        .unwrap();
    assert_inbox_mark_read(&server, &alice, access, bob, &second)
        .await
        .unwrap();
    assert_inbox_caller_boundaries(&server, access, bob, second["slug"].as_str().unwrap()).await;
    assert_inbox_release_gate(server, access).await;
}

async fn welcome(server: &Server, browser: &str, slug: &str, member: &str) {
    for (path, body) in [
        (
            "/v1/namespaces/team/spaces".to_owned(),
            json!({"name": slug.replace('-', " ")}),
        ),
        (
            format!("/v1/namespaces/team/spaces/{slug}/members"),
            json!({"person": member, "role": "contributor"}),
        ),
    ] {
        let response = server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(browser)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED, "{path}");
    }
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
    assert!(document["paths"]["/v1/namespaces/{namespace}/inbox/mark-read"]["post"].is_object());
    let public_doc: Value = server
        .get("/api/v1/openapi.json")
        .await
        .json()
        .await
        .unwrap();
    assert!(public_doc["paths"]["/v1/namespaces/{namespace}/inbox"]["get"].is_object());
    assert!(public_doc["paths"]["/v1/namespaces/{namespace}/inbox/{update}"]["get"].is_object());
    for hidden in [
        "/v1/namespaces/{namespace}/inbox/counts",
        "/v1/namespaces/{namespace}/inbox/mark-read",
    ] {
        assert!(public_doc["paths"].get(hidden).is_none());
    }
}

async fn check_inbox_restart_and_erase(
    server: Server,
    users: &[(&str, &str)],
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

    let server = Server::restart_with_users(server.stop_gracefully().await, users).await;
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

    let dir = server.stop_gracefully().await;
    erase_space(&dir, team_id, first_id).await?;
    let server = Server::restart_with_users(dir, users).await;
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
    let agent = authorize_agent_in_space(
        server,
        alice,
        second["slug"].as_str().context("slug")?,
        "inbox-live-agent",
    )
    .await;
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
        &agent,
        "join_space",
        json!({"name": "inbox-live-agent", "code": prompt["join_code"]}),
    )
    .await;
    ensure!(joined["join"] == "joined", "agent join: {joined}");
    let task = call(
        server,
        &agent,
        "start_task",
        json!({"space_id": second["id"], "title": "Live sprint"}),
    )
    .await;
    call(
        server,
        &agent,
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

pub(crate) async fn get_inbox(server: &Server, bearer: &str, path: &str) -> Result<Value> {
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
    wait_for_inbox_update(server, bearer, path, |_| true).await
}

pub(crate) async fn wait_for_inbox_update(
    server: &Server,
    bearer: &str,
    path: &str,
    matches: impl Fn(&Value) -> bool,
) -> Result<Value> {
    timeout(DELIVERY_WAIT_TIMEOUT, async {
        loop {
            let page = get_inbox(server, bearer, path).await?;
            if page["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(&matches))
            {
                return Ok::<_, anyhow::Error>(page);
            }
            sleep(POLL).await;
        }
    })
    .await
    .with_context(|| format!("inbox item timeout {path}"))?
}

async fn assert_inbox_caller_boundaries(
    server: &Server,
    access: &str,
    bob: &str,
    space_slug: &str,
) {
    let path = "/api/v1/namespaces/team/inbox/counts";
    assert_problem(
        server
            .json(Method::GET, path, Value::Null, Some(access))
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        server
            .json(
                Method::POST,
                "/api/v1/namespaces/team/inbox/mark-read",
                json!({"update":"up_7k2m","read":true}),
                Some(access),
            )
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
    for body in [json!({"update":"up_7k2m","read":true}), json!({})] {
        let response = post_mark_read(server, bob, TEST_USERNAME, None, &body).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    assert_inbox_nonbrowser_callers(server, space_slug).await;
}

async fn assert_inbox_nonbrowser_callers(server: &Server, space_slug: &str) {
    let cli = server.tokens().await;
    let agent = authorize_agent_in_space(server, &cli, space_slug, "counts-agent").await;
    for (tokens, counts_code, mark_code) in [
        (cli, "caller.browser_only", "caller.browser_only"),
        (agent, "caller.person_only", "caller.browser_only"),
    ] {
        let access = tokens["access_token"].as_str().unwrap();
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(access)
            .send()
            .await
            .unwrap();
        let problem = assert_problem(response, StatusCode::FORBIDDEN, counts_code).await;
        if counts_code == "caller.browser_only" {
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
        let response = post_mark_read(
            server,
            access,
            "team",
            None,
            &json!({"update":"up_7k2m","read":true}),
        )
        .await;
        assert_problem(response, StatusCode::FORBIDDEN, mark_code).await;
        let response = server
            .json(
                Method::POST,
                "/api/v1/namespaces/team/inbox/mark-read",
                json!({"update":"up_7k2m","read":true}),
                Some(access),
            )
            .await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}

async fn assert_inbox_release_gate(server: Server, access: &str) {
    let server = Server::restart_configured(server.stop().await, |c| {
        c["release"]["inbox"] = json!(false);
    })
    .await;
    let cli = server.tokens().await;
    let cli_token = cli["access_token"].as_str().unwrap();
    let gate = (StatusCode::NOT_IMPLEMENTED, "server.feature_unsupported");
    let miss = (StatusCode::NOT_FOUND, "not_found.generic");
    for (bearer, (status, code)) in [
        (access, gate),
        ("bad", (StatusCode::UNAUTHORIZED, "auth.unauthorized")),
    ] {
        for path in [
            "/v1/namespaces/team/inbox/counts",
            "/v1/namespaces/team/inbox",
            "/v1/namespaces/team/inbox/up_7k2m",
            "/v1/namespaces/team/requests?view=inbox",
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
    for (path, (status, code)) in [
        ("/api/v1/namespaces/team/inbox", gate),
        ("/api/v1/namespaces/team/requests?view=inbox", gate),
        ("/api/v1/namespaces/team/inbox/counts", miss),
        ("/api/v1/namespaces/team/inbox/mark-read", miss),
    ] {
        let res = server
            .json(Method::GET, path, Value::Null, Some(cli_token))
            .await;
        assert_problem(res, status, code).await;
    }
    assert_mark_read_release_gate(&server, access, cli_token).await;
    server.stop().await;
}

async fn assert_mark_read_release_gate(server: &Server, access: &str, cli_token: &str) {
    for (bearer, status, code) in [
        (
            access,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        ),
        ("bad", StatusCode::UNAUTHORIZED, "auth.unauthorized"),
    ] {
        let response = post_mark_read(
            server,
            bearer,
            "team",
            None,
            &json!({"update":"up_7k2m","read":true}),
        )
        .await;
        assert_eq!(response.status(), status);
        let problem = response.json::<Value>().await.unwrap();
        assert_eq!(problem["code"], code);
        if status == StatusCode::NOT_IMPLEMENTED {
            assert_eq!(problem["exit_code"], 7);
        }
    }
    let pub_mark = server
        .json(
            Method::POST,
            "/api/v1/namespaces/team/inbox/mark-read",
            json!({"update":"up_7k2m","read":true}),
            Some(cli_token),
        )
        .await;
    assert_problem(pub_mark, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn assert_inbox_mark_read(
    server: &Server,
    alice: &Value,
    access: &str,
    bob: &str,
    second: &Value,
) -> Result<()> {
    let account_id = decode_claims(access)["sub"]
        .as_str()
        .context("account sub")?
        .to_owned();
    let shared_code = shared_account_update(server, access).await?;
    assert_mark_read_validation_and_scope(server, access, bob, &shared_code).await?;
    let rev0 = account_display_revision(server, &account_id).await?;
    let key = Uuid::now_v7().to_string();
    let personal_before =
        assert_mark_read_toggle(server, access, &account_id, &shared_code, (rev0, &key)).await?;
    assert_mark_read_replay_and_noop(server, access, &account_id, &shared_code, (&key, rev0))
        .await?;
    assert_mark_read_unread_restore(
        server,
        access,
        &account_id,
        &shared_code,
        (&key, rev0 + 1, personal_before),
    )
    .await?;
    let (newest, middle, oldest) = seed_three_task_updates(server, alice, access, second).await?;
    assert_mark_read_through(
        server,
        access,
        &account_id,
        (&newest, &middle, &oldest),
        rev0 + 2,
    )
    .await?;
    assert_mark_read_expired(server, access, &account_id, &newest).await
}

async fn shared_account_update(server: &Server, access: &str) -> Result<String> {
    let personal = get_inbox(
        server,
        access,
        &format!("/v1/namespaces/{TEST_USERNAME}/inbox"),
    )
    .await?;
    let team = get_inbox(server, access, "/v1/namespaces/team/inbox").await?;
    let team_codes: HashSet<&str> = team["items"]
        .as_array()
        .context("team items")?
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    personal["items"]
        .as_array()
        .context("personal items")?
        .iter()
        .filter_map(|item| item["id"].as_str())
        .find(|id| team_codes.contains(id))
        .map(str::to_owned)
        .context("shared account update across personal and team namespaces")
}

async fn assert_mark_read_validation_and_scope(
    server: &Server,
    access: &str,
    bob: &str,
    team_code: &str,
) -> Result<()> {
    let key = Uuid::now_v7().to_string();
    for bad in [
        json!({}),
        json!({"update": team_code, "read": true, "extra": 1}),
        json!({"update": team_code, "through": team_code}),
        json!({"through": team_code, "read": true}),
        json!({"update": "bad", "read": true}),
        json!({"through": "bad"}),
        json!({"update": team_code, "read": "yes"}),
    ] {
        let res = post_mark_read(server, access, "team", Some(&key), &bad).await;
        assert_problem(res, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    }
    let missing = post_mark_read(
        server,
        access,
        "team",
        Some(&key),
        &json!({"update": "up_7k2m", "read": true}),
    )
    .await;
    assert_problem(missing, StatusCode::NOT_FOUND, "not_found.generic").await;
    let foreign_update = post_mark_read(
        server,
        bob,
        "team",
        None,
        &json!({"update": team_code, "read": true}),
    )
    .await;
    assert_problem(foreign_update, StatusCode::NOT_FOUND, "not_found.generic").await;
    // Failed validation and missing-anchor checks above must not have claimed `key`.
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            Some(&key),
            &json!({"update": team_code, "read": false}),
        )
        .await?,
        0
    );
    Ok(())
}

async fn assert_mark_read_toggle(
    server: &Server,
    access: &str,
    account_id: &str,
    shared_code: &str,
    (rev0, key): (i64, &str),
) -> Result<u64> {
    let personal_before = unread_count(server, access, TEST_USERNAME).await?;
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            Some(key),
            &json!({"update": shared_code, "read": true}),
        )
        .await?,
        1
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev0 + 1
    );
    assert_eq!(
        unread_count(server, access, TEST_USERNAME).await?,
        personal_before - 1
    );
    assert!(inbox_item_read(server, access, TEST_USERNAME, shared_code).await?);
    Ok(personal_before)
}

async fn assert_mark_read_replay_and_noop(
    server: &Server,
    access: &str,
    account_id: &str,
    shared_code: &str,
    (key, rev0): (&str, i64),
) -> Result<()> {
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            Some(key),
            &json!({"update": shared_code, "read": true}),
        )
        .await?,
        1
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev0 + 1
    );
    for (ns, body) in [
        ("team", json!({"update": shared_code, "read": false})),
        (TEST_USERNAME, json!({"update": shared_code, "read": true})),
    ] {
        assert_problem(
            post_mark_read(server, access, ns, Some(key), &body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
    }
    for body in [json!({"update": shared_code, "read": true}), json!({})] {
        assert_problem(
            post_mark_read(server, access, "bob", Some(key), &body).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            None,
            &json!({"update": shared_code, "read": true}),
        )
        .await?,
        0
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev0 + 1
    );
    Ok(())
}

async fn assert_mark_read_unread_restore(
    server: &Server,
    access: &str,
    account_id: &str,
    shared_code: &str,
    (key, rev_before, personal_before): (&str, i64, u64),
) -> Result<()> {
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            None,
            &json!({"update": shared_code, "read": false}),
        )
        .await?,
        1
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev_before + 1
    );
    assert_eq!(
        unread_count(server, access, TEST_USERNAME).await?,
        personal_before
    );
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            Some(key),
            &json!({"update": shared_code, "read": true}),
        )
        .await?,
        1
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev_before + 1
    );
    assert!(!inbox_item_read(server, access, "team", shared_code).await?);
    Ok(())
}

async fn seed_three_task_updates(
    server: &Server,
    alice: &Value,
    access: &str,
    second: &Value,
) -> Result<(String, String, String)> {
    let slug = second["slug"].as_str().context("slug")?;
    let agent = authorize_agent_in_space(server, alice, slug, "inbox-mark-agent").await;
    let prompt = list_page(
        server,
        alice,
        &format!("/v1/namespaces/team/spaces/{slug}/join-prompt"),
        &[("tool", "other")],
    )
    .await;
    let join = json!({"name": "inbox-mark-agent", "code": prompt["join_code"]});
    call(server, &agent, "join_space", join).await;
    for title in ["Mark middle", "Mark newest"] {
        sleep(Duration::from_millis(20)).await;
        let start = json!({"space_id": second["id"], "title": title});
        let task = call(server, &agent, "start_task", start).await;
        let finish =
            json!({"task_id": task["task_id"], "state": "done", "result": {"headline": title}});
        call(server, &agent, "finish_task", finish).await;
    }
    let page = timeout(TEST_TIMEOUT, async {
        loop {
            let page = get_inbox(
                server,
                access,
                "/v1/namespaces/team/inbox?kind=results_and_tasks&limit=5",
            )
            .await?;
            if page["items"]
                .as_array()
                .is_some_and(|items| items.len() >= 3)
            {
                return Ok::<_, anyhow::Error>(page);
            }
            sleep(POLL).await;
        }
    })
    .await??;
    let items = page["items"].as_array().context("task items")?;
    Ok((
        items[0]["id"].as_str().context("newest")?.to_owned(),
        items[1]["id"].as_str().context("middle")?.to_owned(),
        items[2]["id"].as_str().context("oldest")?.to_owned(),
    ))
}

async fn assert_mark_read_through(
    server: &Server,
    access: &str,
    account_id: &str,
    (newest, middle, oldest): (&str, &str, &str),
    rev_before: i64,
) -> Result<()> {
    let key = Uuid::now_v7().to_string();
    let expected = unread_count(server, access, "team").await? - 1;
    let body = json!({"through": middle});
    assert_eq!(
        mark_read_ok(server, access, "team", Some(&key), &body).await?,
        expected
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev_before + 1
    );
    assert_eq!(unread_count(server, access, "team").await?, 1);
    assert!(!inbox_item_read(server, access, "team", newest).await?);
    assert!(inbox_item_read(server, access, "team", middle).await?);
    assert!(inbox_item_read(server, access, "team", oldest).await?);
    assert_eq!(
        mark_read_ok(server, access, "team", Some(&key), &body).await?,
        expected
    );
    assert_eq!(
        account_display_revision(server, account_id).await?,
        rev_before + 1
    );
    assert_eq!(
        mark_read_ok(
            server,
            access,
            "team",
            None,
            &json!({"update": oldest, "read": false})
        )
        .await?,
        1
    );
    assert_eq!(mark_read_ok(server, access, "team", None, &body).await?, 1);
    Ok(())
}

async fn assert_mark_read_expired(
    server: &Server,
    access: &str,
    account_id: &str,
    newest: &str,
) -> Result<()> {
    expire_notification_row(server, account_id, newest).await?;
    for body in [
        json!({"update": newest, "read": true}),
        json!({"through": newest}),
    ] {
        assert_problem(
            post_mark_read(server, access, "team", None, &body).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    Ok(())
}

async fn inbox_item_read(server: &Server, access: &str, ns: &str, code: &str) -> Result<bool> {
    let page = get_inbox(
        server,
        access,
        &format!("/v1/namespaces/{ns}/inbox?limit=20"),
    )
    .await?;
    page["items"]
        .as_array()
        .context("items")?
        .iter()
        .find(|item| item["id"] == code)
        .and_then(|item| item["read"].as_bool())
        .context("read flag on list item")
}

async fn post_mark_read(
    server: &Server,
    bearer: &str,
    ns: &str,
    key: Option<&str>,
    body: &Value,
) -> reqwest::Response {
    let mut req = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{ns}/inbox/mark-read"),
            "127.0.0.1",
        )
        .bearer_auth(bearer);
    if let Some(key) = key {
        req = req.header("Idempotency-Key", key);
    }
    req.json(body).send().await.unwrap()
}

pub(crate) async fn mark_read_ok(
    server: &Server,
    bearer: &str,
    ns: &str,
    key: Option<&str>,
    body: &Value,
) -> Result<u64> {
    let res = post_mark_read(server, bearer, ns, key, body).await;
    ensure!(
        res.status() == StatusCode::OK,
        "mark-read status {}",
        res.status()
    );
    let payload: Value = res.json().await?;
    ensure!(payload["outcome"] == "done", "mark-read payload: {payload}");
    payload["marked"].as_u64().context("marked count")
}

async fn account_display_revision(server: &Server, account_id: &str) -> Result<i64> {
    let db = server.open_database().await;
    let id = Uuid::parse_str(account_id)?;
    let query = Query::select()
        .column(Alias::new("display_revision"))
        .from(Alias::new("account"))
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .to_owned();
    let row = db.query_one(&query).await?.context("account row missing")?;
    let rev: i64 = row.try_get_by_index(0)?;
    db.close().await?;
    Ok(rev)
}

async fn expire_notification_row(server: &Server, account_id: &str, code: &str) -> Result<()> {
    let db = server.open_database().await;
    let id = Uuid::parse_str(account_id)?;
    let old = (Utc::now() - TimeDelta::days(91)).fixed_offset();
    let sub = Query::select()
        .column(Alias::new("notification_id"))
        .from(Alias::new("notification_code"))
        .and_where(Expr::col(Alias::new("account_id")).eq(id))
        .and_where(Expr::col(Alias::new("code")).eq(code))
        .to_owned();
    let update = Query::update()
        .table(Alias::new("notification"))
        .value(Alias::new("occurred_at"), old)
        .and_where(Expr::col(Alias::new("account_id")).eq(id))
        .and_where(Expr::col(Alias::new("id")).in_subquery(sub))
        .to_owned();
    db.execute(&update).await?;
    db.close().await?;
    Ok(())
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
    let server = Server::configured(|c| email_cfg(c, &iss, &stub_url, Some("2s"))).await;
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
    let dir = server.stop_gracefully().await;
    delete_digest_setting(&dir, bob_id).await?;
    let server =
        Server::restart_configured(dir, |c| email_cfg(c, &iss, &stub_url, Some("2s"))).await;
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

pub(crate) fn mail_contains(mail: &RecordedMail, needle: &str) -> bool {
    mail.text.as_deref().is_some_and(|t| t.contains(needle))
        && mail
            .html
            .as_deref()
            .is_some_and(|h| without_bdi(h).contains(needle))
}

/// HTML isolates each name in `<bdi>`, which splits a sentence that holds one.
pub(crate) fn without_bdi(html: &str) -> String {
    html.replace("<bdi>", "").replace("</bdi>", "")
}

fn assert_digest_mail(mail: &RecordedMail, expected: &str) {
    assert!(
        mail.subject
            .as_deref()
            .is_some_and(|s| s.contains(" update"))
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

pub(crate) fn email_cfg(c: &mut Value, iss: &Value, stub_url: &Url, digest: Option<&str>) {
    c["release"]["web_api"] = json!(true);
    c["release"]["profile"] = json!(true);
    c["identity"]["sign_up"] = json!("open");
    c["identity"]["issuers"] = json!([iss]);
    c["bases"]["web"] = json!("https://lorebay.example.com");
    c["notifications"]["unsubscribe_keys"] = json!({"1": URL_SAFE_NO_PAD.encode([7_u8; 32])});
    if let Some(d) = digest {
        c["emails"]["advanced"]["digest_every"] = json!(d);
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

pub(crate) async fn wait_for_mail(
    stub: &MailStub,
    start: usize,
    domain: &str,
    to: &str,
    pred: impl Fn(&RecordedMail) -> bool,
) -> Result<RecordedMail> {
    timeout(DELIVERY_WAIT_TIMEOUT, async {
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

async fn authorize_agent_in_space(
    server: &Server,
    person: &Value,
    space_slug: &str,
    name: &str,
) -> Value {
    let client_id = server.register_client(name).await;
    let tokens = exchange_client_with(server, &client_id, person, REDIRECT_URI, Some(false)).await;
    join_agent_in_space(server, person, &tokens, space_slug, name).await;
    tokens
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

#[tokio::test]
async fn goal_health_change_notifies_owner_only_when_caused_by_another_member() -> Result<()> {
    let (issuer, stub) = (TestIssuer::start().await?, MailStub::start().await?);
    let (stub_url, iss) = (stub.base_url()?, issuer.settings());
    let server = Server::configured(|c| email_cfg(c, &iss, &stub_url, None)).await;
    let alice = login(&server, TEST_USERNAME).await;
    let (_, bob_jwt) = setup_hosted_bob(&server, &issuer, &stub).await?;
    let space = create_space(&server, &alice, "Annual plans").await;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &alice, slug, "bob").await?;
    let mail_before = stub.messages().len();
    let goals = format!("/v1/namespaces/team/spaces/{slug}/goals");
    let goal = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    for _ in 0..2 {
        server
            .internal(Method::POST, &goals, "127.0.0.1")
            .bearer_auth(&bob_jwt)
            .json(&goal)
            .send()
            .await?
            .error_for_status()?;
    }
    let fail = json!({"verdict":"fail","note":"Blocked","wording_version":1});
    server
        .internal(
            Method::POST,
            &format!("{goals}/G-2/checks/C-1/findings"),
            "127.0.0.1",
        )
        .bearer_auth(&bob_jwt)
        .json(&fail)
        .send()
        .await?
        .error_for_status()?;
    request(
        &server,
        &alice,
        Method::POST,
        &format!("{goals}/G-1/checks/C-1/findings"),
        fail,
    )
    .await
    .error_for_status()?;
    let inbox = "/v1/namespaces/team/inbox?kind=goals";
    let page = wait_for_inbox_update(&server, &bob_jwt, inbox, |item| item["record_key"] == "G-1")
        .await
        .context("Bob's Goal update for G-1")?;
    let items = page["items"].as_array().context("items")?;
    ensure!(items.len() == 1 && items[0]["kind"] == "goal", "{items:?}");
    ensure!(
        items[0]["text"] == "G-1 Launch plan is Off track · C-1 failed · Annual plans",
        "{items:?}"
    );
    let code = items[0]["id"].as_str().context("update code")?;
    assert_goal_inbox_record(&server, &bob_jwt, code, "G-1").await?;
    assert_no_goal_email(&server, &issuer, &stub, mail_before).await?;
    server.stop().await;
    Ok(())
}

async fn assert_no_goal_email(
    server: &Server,
    issuer: &TestIssuer,
    stub: &MailStub,
    mail_before: usize,
) -> Result<()> {
    let claims =
        json!({"sub": "bob-mailgun-sub", "email": "bob@example.com", "email_verified": true});
    hosted_device(server, &issuer.sign(&claims)?, 3).await?;
    wait_for_mail(
        stub,
        mail_before,
        "sec.example.com",
        "bob@example.com",
        |m| {
            m.subject
                .as_deref()
                .is_some_and(|s| s.contains("New sign-in"))
        },
    )
    .await
    .context("Bob's New sign-in email")?;
    ensure!(
        !stub
            .messages()
            .into_iter()
            .skip(mail_before)
            .any(|m| mail_contains(&m, "G-1") || mail_contains(&m, "Off track"))
    );
    Ok(())
}

#[tokio::test]
async fn goal_passed_on_after_org_departure_notifies_space_owner() -> Result<()> {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let alice_token = alice["access_token"]
        .as_str()
        .context("alice token")?
        .to_owned();
    let server =
        restart_on_database_accounts(server.stop_gracefully().await, &[TEST_USERNAME]).await;
    let (ren, ren_id) = join_ren(&server).await;
    let ren_token = ren["access_token"].as_str().context("ren token")?;
    let space = create_space(&server, &alice, "Annual plans").await;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &alice, slug, "ren").await?;
    let goal = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    let goals = format!("/v1/namespaces/team/spaces/{slug}/goals");
    server
        .internal(Method::POST, &goals, "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&goal)
        .send()
        .await?
        .error_for_status()?;
    let leave = format!("/v1/namespaces/team/people/{ren_id}");
    server
        .internal(Method::DELETE, &leave, "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&json!({"confirm": true}))
        .send()
        .await?
        .error_for_status()?;
    let inbox = "/v1/namespaces/team/inbox?kind=people_and_spaces";
    let page = wait_for_inbox_update(&server, &alice_token, inbox, |item| {
        item["kind"] == "org" && item["record_key"] == "G-1"
    })
    .await
    .context("Alice's Org update for G-1")?;
    let item = page["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["record_key"] == "G-1"))
        .context("G-1 Org item")?;
    ensure!(
        item["text"] == "Ren left Team: G-1 in Annual plans passed to you",
        "{item}"
    );
    let code = item["id"].as_str().context("update code")?;
    assert_goal_inbox_record(&server, &alice_token, code, "G-1").await?;
    server.stop().await;
    Ok(())
}

async fn assert_goal_inbox_record(
    server: &Server,
    bearer: &str,
    code: &str,
    key: &str,
) -> Result<()> {
    let shown = get_inbox(server, bearer, &format!("/v1/namespaces/team/inbox/{code}")).await?;
    ensure!(
        shown["records"][0]["kind"] == "goal" && shown["records"][0]["key"] == key,
        "{shown}"
    );
    ensure!(
        shown["records"][0]["short_link"]
            .as_str()
            .is_some_and(|s| s.contains("/g/")),
        "{shown}"
    );
    Ok(())
}

#[tokio::test]
async fn relayed_confirm_on_off_track_goal_writes_no_health_update() -> Result<()> {
    let server = two_people().await;
    let alice = login(&server, TEST_USERNAME).await;
    let bob = login(&server, "bob").await;
    let space = create_space(&server, &alice, "Annual plans").await;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &alice, slug, "bob").await?;
    let juno = authorize_agent_in_space(&server, &alice, slug, "Juno").await;
    let goals = format!("/v1/namespaces/team/spaces/{slug}/goals");
    let body = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    let g1 = post_ok(&server, &alice, &goals, body.clone()).await?;
    post_ok(&server, &alice, &goals, body).await?;
    let g1_id = Uuid::parse_str(g1["id"].as_str().context("g1 id")?)?;
    mark_goal_off_track(&server.directory, g1_id).await?;
    let pass = json!({"verdict":"pass","evidence":"https://ci.example.com/1","wording_version":1});
    let c1_g1 = format!("{goals}/G-1/checks/C-1/findings");
    post_ok(&server, &bob, &c1_g1, pass).await?;
    let g1_page = list_page(&server, &alice, &format!("{goals}/G-1"), &[]).await;
    let rev = g1_page["revision"].as_i64().context("g1 revision")?;
    let req_id = g1_page["waiting"][0]["request"]["id"]
        .as_str()
        .context("g1 request id")?;
    let confirm = json!({"revision": rev, "confirm": true, "quote": "Ship G-1"});
    post_ok(&server, &juno, &format!("{goals}/G-1/confirm"), confirm).await?;
    let not_me = format!("/v1/namespaces/team/spaces/{slug}/requests/{req_id}/not-me");
    let preview: Value = request(
        &server,
        &juno,
        Method::POST,
        &not_me,
        json!({"quote": "Not me"}),
    )
    .await
    .json()
    .await?;
    let take_back = json!({"quote": "Not me", "confirm": true, "preview": preview["preview"]});
    post_ok(&server, &juno, &not_me, take_back).await?;
    let fail = json!({"verdict":"fail","note":"Blocked","wording_version":1});
    let c1_g2 = format!("{goals}/G-2/checks/C-1/findings");
    post_ok(&server, &bob, &c1_g2, fail).await?;
    let token = alice["access_token"].as_str().context("alice token")?;
    let inbox = "/v1/namespaces/team/inbox?kind=goals";
    let page = wait_for_inbox_update(&server, token, inbox, |i| i["record_key"] == "G-2")
        .await
        .context("Alice's Goal update for G-2")?;
    let items = page["items"].as_array().context("items")?;
    ensure!(
        items.len() == 1 && items[0]["record_key"] == "G-2",
        "{items:?}"
    );
    server.stop().await;
    Ok(())
}

async fn post_ok(server: &Server, caller: &Value, path: &str, body: Value) -> Result<Value> {
    let response = request(server, caller, Method::POST, path, body).await;
    Ok(response.error_for_status()?.json().await?)
}

async fn mark_goal_off_track(dir: &Directory, goal_id: Uuid) -> Result<()> {
    let db = dir.open_database().await;
    let mut terms = Query::update();
    terms
        .table(Alias::new("space_goal_terms"))
        .value(Alias::new("deadline"), "2020-01-01")
        .and_where(Expr::col(Alias::new("goal_id")).eq(goal_id));
    db.execute(&terms).await?;
    let mut goal = Query::update();
    goal.table(Alias::new("space_goal"))
        .value(Alias::new("health"), "off_track")
        .value(Alias::new("health_rules"), json!(["past_deadline"]))
        .and_where(Expr::col(Alias::new("id")).eq(goal_id));
    db.execute(&goal).await?;
    db.close().await?;
    Ok(())
}
