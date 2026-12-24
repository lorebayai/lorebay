use std::str::from_utf8;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use tempfile::TempDir;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::{Instant, sleep, timeout};

use crate::helpers::{
    DEVICE_A, Directory, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    create_password_session_ok, create_space, create_space_with_slug, namespace_space_path,
    password_session, request, two_people,
};
use crate::space_members::helpers::add;
use crate::space_members::person_id;
use crate::tasks::helpers::create;

#[tokio::test]
async fn list_task_viewers_returns_people_once_and_checks_access() -> Result<()> {
    let server = Server::start().await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let writer = server.tokens().await;
    let space = create_space(&server, &writer, "Live").await;
    let agent = authorize_for(&server, &writer, "Live agent").await;
    let id = space["id"].as_str().unwrap();
    let task = create(&server, &agent, id, "Live task").await;
    let path = namespace_space_path(id);
    let mut first = events(&server, &tokens, &format!("{path}/changes?live_view=T-1")).await?;
    let _second = events(&server, &tokens, &format!("{path}/changes?live_view=T-1")).await?;
    first.hint("live_view", "presence").await?;
    let route = format!("{path}/tasks/{}/viewers", task["task_id"].as_str().unwrap());
    let viewer = json!({
        "id": person_id(&server, &writer, TEST_USERNAME).await,
        "username": TEST_USERNAME,
        "name": TEST_USERNAME,
        "role": "owner",
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let body: Value = browser_get(&server, &tokens, &route)
            .await?
            .error_for_status()?
            .json()
            .await?;
        if body["people"]
            .as_array()
            .is_some_and(|people| people.len() == 1)
        {
            assert_eq!(body["people"][0], viewer);
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "presence never became visible: {body}"
        );
        yield_now().await;
    }
    assert_problem(
        browser_get(&server, &tokens, &format!("{path}/tasks/T-999/viewers")).await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    Ok(())
}

#[tokio::test]
async fn list_space_viewers_preserves_order_omits_unknown_ids_and_limits_input() -> Result<()> {
    let server = Server::start().await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let writer = server.tokens().await;
    let space = create_space(&server, &writer, "Live").await;
    let agent = authorize_for(&server, &writer, "Live agent").await;
    let id = space["id"].as_str().unwrap();
    let first = create(&server, &agent, id, "First").await;
    let second = create(&server, &agent, id, "Second").await;
    let path = namespace_space_path(id);
    let route = format!("{path}/viewers");
    let mut page = events(&server, &tokens, &format!("{path}/changes?live_view=T-1")).await?;
    page.hint("live_view", "presence").await?;
    let body: Value = browser_get(
        &server,
        &tokens,
        &format!(
            "{route}?ids={},unknown,{}",
            second["task_id"].as_str().unwrap(),
            first["task_id"].as_str().unwrap()
        ),
    )
    .await?
    .error_for_status()?
    .json()
    .await?;
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        body["items"][0],
        json!({"id":second["task_id"],"people":[]})
    );
    assert_eq!(body["items"][1]["id"], first["task_id"]);
    assert_eq!(body["items"][1]["people"].as_array().unwrap().len(), 1);
    for query in [
        String::new(),
        format!(
            "?ids={}",
            vec![first["task_id"].as_str().unwrap(); 21].join(",")
        ),
    ] {
        assert_problem(
            browser_get(&server, &tokens, &format!("{route}{query}")).await?,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    Ok(())
}

#[tokio::test]
async fn list_space_viewers_masks_bad_ids_when_space_is_inaccessible() -> Result<()> {
    let server = two_people().await;
    let owner = server.tokens().await;
    let bob: Value = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await
        .error_for_status()?
        .json()
        .await?;
    create_space_with_slug(&server, &owner, "Private", "private-space").await;
    let missing = namespace_space_path("missing-space");
    let private = namespace_space_path("private-space");
    for query in ["", "?ids=one&ids=two", "?ids=%FF"] {
        let mut problems = Vec::new();
        for space in [&missing, &private] {
            problems.push(
                assert_problem(
                    browser_get(&server, &bob, &format!("{space}/viewers{query}")).await?,
                    StatusCode::NOT_FOUND,
                    "not_found.generic",
                )
                .await,
            );
        }
        assert_eq!(problems[0], problems[1]);
    }
    let owner = create_password_session_ok(&server, DEVICE_A).await;
    for (query, status, code) in [
        (
            "?ids=one&ids=two",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        ("?ids=%FF", StatusCode::BAD_REQUEST, "validation.malformed"),
    ] {
        let response = browser_get(&server, &owner, &format!("{private}/viewers{query}")).await?;
        assert_problem(response, status, code).await;
    }
    Ok(())
}

#[tokio::test]
async fn list_task_viewers_is_unsupported_when_presence_is_off() -> Result<()> {
    let server = Server::configured(|config| config["release"]["presence"] = json!(false)).await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let writer = server.tokens().await;
    let space = create_space(&server, &writer, "Live").await;
    let agent = authorize_for(&server, &writer, "Live agent").await;
    let id = space["id"].as_str().unwrap();
    create(&server, &agent, id, "Live task").await;
    let path = namespace_space_path(id);
    assert_problem(
        browser_get(&server, &tokens, &format!("{path}/tasks/T-1/viewers")).await?,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    Ok(())
}

#[tokio::test]
async fn watch_changes_sends_shutdown_frame() -> Result<()> {
    let mut server = Server::start().await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let mut stream = events(&server, &tokens, "/v1/namespaces/team/changes").await?;
    server.begin_shutdown();
    loop {
        let frame = stream.frame().await?;
        if frame.starts_with("event: end") {
            assert!(frame.contains("shutdown"), "{frame}");
            break;
        }
    }
    server.finish_shutdown().await;
    Ok(())
}

#[tokio::test]
async fn watch_changes_resyncs_when_page_was_read_before_server_started() -> Result<()> {
    let server = Server::start().await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;

    let path = "/v1/namespaces/team/changes?read_ms_ago=600000";
    let mut page = events(&server, &tokens, path).await?;

    let frame = page.frame().await?;
    assert!(frame.starts_with("event: resync"), "{frame}");
    Ok(())
}

async fn browser_get(server: &Server, tokens: &Value, path: &str) -> Result<Response> {
    Ok(server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await?)
}

pub(super) struct Events {
    response: Response,
    buffer: String,
}

impl Events {
    async fn frame(&mut self) -> Result<String> {
        timeout(Duration::from_secs(40), async {
            loop {
                let block = self.block().await?;
                // Keep-alive comments would otherwise restart the limit forever.
                if !block.starts_with(':') {
                    return Ok(block);
                }
            }
        })
        .await?
    }

    async fn block(&mut self) -> Result<String> {
        loop {
            if let Some(end) = self.buffer.find("\n\n") {
                let block = self.buffer[..end].to_owned();
                self.buffer.drain(..end + 2);
                return Ok(block);
            }
            let chunk = self
                .response
                .chunk()
                .await?
                .context("stream ended without frame")?;
            self.buffer.push_str(from_utf8(&chunk)?);
        }
    }

    pub(super) async fn hint(&mut self, scope: &str, kind: &str) -> Result<Value> {
        let hints = self.hints_until(scope, kind).await?;
        hints.into_iter().last().context("no hint")
    }

    /// Waits for the feed's `person` hint, or the `resync` a revision poll can send in its place.
    pub(super) async fn feed_change(&mut self) -> Result<()> {
        timeout(Duration::from_secs(10), async {
            loop {
                if reports_feed_change(&self.frame().await?)? {
                    return Ok::<_, anyhow::Error>(());
                }
            }
        })
        .await
        .context("waiting for the person feed to change")?
    }

    /// The hints up to and including the first of `kind` in `scope`.
    pub(super) async fn hints_until(&mut self, scope: &str, kind: &str) -> Result<Vec<Value>> {
        timeout(Duration::from_secs(10), async {
            let mut hints = Vec::new();
            loop {
                let frame = self.frame().await?;
                if !frame.starts_with("event: hint") {
                    continue;
                }
                let body = hint_body(&frame)?;
                assert!(
                    body.as_object()
                        .unwrap()
                        .keys()
                        .all(|key| ["scope", "kinds", "at"].contains(&key.as_str()))
                );
                let found = body["scope"] == scope
                    && body["kinds"].as_array().unwrap().contains(&json!(kind));
                hints.push(body);
                if found {
                    return Ok(hints);
                }
            }
        })
        .await
        .with_context(|| format!("waiting for {scope}/{kind}"))?
    }
}

pub(super) async fn events(server: &Server, tokens: &Value, path: &str) -> Result<Events> {
    let response = reqwest::Client::new()
        .get(format!("http://{}{path}", server.internal_listen_address))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await?;
    ensure!(
        response.status() == StatusCode::OK,
        "expected SSE, got {}",
        response.status()
    );
    assert!(
        response.headers()["content-type"]
            .to_str()?
            .starts_with("text/event-stream")
    );
    Ok(Events {
        response,
        buffer: String::new(),
    })
}

fn reports_feed_change(frame: &str) -> Result<bool> {
    if frame.starts_with("event: resync") {
        let body = hint_body(frame)?;
        let scopes = body["scopes"].as_array().context("missing resync scopes")?;
        return Ok(scopes.contains(&json!("person")));
    }
    if !frame.starts_with("event: hint") {
        return Ok(false);
    }
    let body = hint_body(frame)?;
    let kinds = body["kinds"].as_array().context("missing hint kinds")?;
    let found = body["scope"] == "person" && kinds.contains(&json!("feed"));
    if found {
        assert_eq!(body["kinds"], json!(["display", "feed"]));
    }
    Ok(found)
}

fn hint_body(frame: &str) -> Result<Value> {
    Ok(serde_json::from_str(
        frame
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .context("missing SSE data")?,
    )?)
}

#[tokio::test]
async fn watch_changes_drops_revoked_space_scope() -> Result<()> {
    let server = two_people().await;
    let owner = server.tokens().await;
    let created = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    let bob: Value = created.error_for_status()?.json().await?;
    create_space_with_slug(&server, &owner, "Team", "team").await;
    let agent = authorize_for(&server, &owner, "Live agent").await;
    add(&server, &owner, "bob", "contributor").await;
    let path = namespace_space_path("team");
    for suffix in ["?live_view=unknown", "?live_view=T-999"] {
        assert_problem(
            browser_get(&server, &bob, &format!("{path}/changes{suffix}")).await?,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    let mut stream = events(&server, &bob, &format!("{path}/changes")).await?;
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{path}/members/bob"),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    sleep(Duration::from_millis(1100)).await;
    create(&server, &agent, "team", "Revoked scope").await;
    stream.hint("space", "access").await?;
    create(&server, &agent, "team", "After drop").await;
    rename_person(&server, &owner, "Tenant sentinel").await;
    tenant_sentinel(&mut stream).await?;
    assert_problem(
        browser_get(&server, &bob, &format!("{path}/changes")).await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    Ok(())
}

#[tokio::test]
async fn watch_changes_crosses_postgres_processes() -> Result<()> {
    let directory = Directory::from(TempDir::new()?).prepare().await;
    if directory.database_url().is_none() {
        return Ok(());
    }
    let server = Server::restart_configured(directory, |config| {
        config["live"]["bus"] = json!("postgres");
        config["jobs"]["leases"] = json!("postgres");
    })
    .await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let writer = server.tokens().await;
    let peer = server
        .start_shared_postgres(|_| {})
        .await
        .context("shared Postgres peer")?;
    let mut stream = events(&peer, &tokens, "/v1/namespaces/team/changes").await?;
    rename_person(&server, &writer, "Cross process").await;
    stream.hint("tenant", "members").await?;
    Ok(())
}

async fn rename_person(server: &Server, tokens: &Value, name: &str) {
    let response = request(
        server,
        tokens,
        Method::PATCH,
        "/v1/me/profile",
        json!({"name":name}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

async fn tenant_sentinel(stream: &mut Events) -> Result<()> {
    timeout(Duration::from_secs(40), async {
        loop {
            let frame = stream.frame().await?;
            if frame.starts_with("event: hint") {
                let body = hint_body(&frame)?;
                assert_ne!(body["scope"], "space");
                if body["scope"] == "tenant"
                    && body["kinds"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("members"))
                {
                    break;
                }
            } else if frame.starts_with("event: resync") {
                let scopes = hint_body(&frame)?["scopes"]
                    .as_array()
                    .context("missing resync scopes")?
                    .clone();
                assert!(!scopes.contains(&json!("space")));
                if scopes.contains(&json!("tenant")) {
                    break;
                }
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("tenant sentinel did not arrive")?
}
