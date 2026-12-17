use std::str::from_utf8;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use chrono::{TimeDelta, Utc};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query};
use tempfile::TempDir;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Directory, Server, Settings, TEST_PASSWORD, assert_problem, authorize_for,
    create_password_session_ok, create_space, create_space_with_slug, namespace_space_path,
    password_session, request, two_people,
};
use crate::space_members::helpers::add;
use crate::tasks::helpers::create;

#[tokio::test]
async fn watch_changes_delivers_committed_hints_and_switcher_places() -> Result<()> {
    let server = Server::configured(|config| config["audit"] = json!(true)).await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let writer = server.tokens().await;
    let space = create_space(&server, &writer, "Live").await;
    let agent = authorize_for(&server, &writer, "Live agent").await;
    let path = namespace_space_path(space["id"].as_str().unwrap());
    let mut namespace = events(&server, &tokens, "/v1/namespaces/team/changes").await?;
    let mut audit = events(&server, &tokens, "/v1/namespaces/team/changes").await?;
    let mut page = events(&server, &tokens, &format!("{path}/changes")).await?;
    let mut switcher = events(
        &server,
        &tokens,
        &format!(
            "/v1/namespaces/team/changes?switcher=bad,{}",
            space["id"].as_str().unwrap()
        ),
    )
    .await?;
    let denied = switcher.hint("switcher", "access").await?;
    assert_eq!(denied["at"], 0);
    create(
        &server,
        &agent,
        space["id"].as_str().unwrap(),
        "Committed task",
    )
    .await;
    rename_person(&server, &writer, "Live changes").await;
    namespace.hint("tenant", "members").await?;
    page.hint("space", "tasks").await?;
    assert_eq!(switcher.hint("switcher", "tasks").await?["at"], 1);
    audit.hint("tenant", "audit").await?;
    let renamed = request(
        &server,
        &writer,
        Method::PATCH,
        &path,
        json!({"name":"Renamed live space"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    page.hint("space", "spaces").await?;
    recover_unsent(&server, &tokens, &mut namespace).await?;
    Ok(())
}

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
            assert!(Uuid::parse_str(body["people"][0].as_str().unwrap()).is_ok());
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
async fn watch_changes_suppresses_presence_when_surface_is_off() -> Result<()> {
    let server = Server::configured(|config| config["release"]["presence"] = json!(false)).await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let writer = server.tokens().await;
    let space = create_space(&server, &writer, "Live").await;
    let agent = authorize_for(&server, &writer, "Live agent").await;
    let id = space["id"].as_str().unwrap();
    create(&server, &agent, id, "Live task").await;
    let path = namespace_space_path(id);
    let mut first = events(&server, &tokens, &format!("{path}/changes?live_view=T-1")).await?;
    let _second = events(&server, &tokens, &format!("{path}/changes?live_view=T-1")).await?;
    create(&server, &agent, id, "Sentinel").await;
    loop {
        let frame = first.frame().await?;
        if !frame.starts_with("event: hint") {
            continue;
        }
        let body = hint_body(&frame)?;
        assert!(
            !body["kinds"]
                .as_array()
                .unwrap()
                .contains(&json!("presence"))
        );
        if body["scope"] == "space" && body["kinds"].as_array().unwrap().contains(&json!("tasks")) {
            break;
        }
    }
    assert_problem(
        browser_get(&server, &tokens, &format!("{path}/tasks/T-1/viewers")).await?,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    Ok(())
}

#[tokio::test]
async fn watch_changes_sends_keep_alive_token_expiry_and_shutdown() -> Result<()> {
    let mut server =
        Server::start_with_settings(Settings::builder().access_seconds(35_u64).build()).await;
    let tokens = create_password_session_ok(&server, DEVICE_A).await;
    let started = Instant::now();
    let mut stream = events(&server, &tokens, "/v1/namespaces/team/changes").await?;
    let mut keep_alives = 0;
    loop {
        let frame = stream.frame().await?;
        if frame == ": keep-alive" {
            keep_alives += 1;
        }
        if frame.starts_with("event: end") {
            assert!(frame.contains("token_expired"), "{frame}");
            break;
        }
    }
    assert!(keep_alives >= 2);
    assert!(started.elapsed() >= Duration::from_secs(30));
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

async fn browser_get(server: &Server, tokens: &Value, path: &str) -> Result<Response> {
    Ok(server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await?)
}

struct Events {
    response: Response,
    buffer: String,
}

impl Events {
    async fn frame(&mut self) -> Result<String> {
        timeout(Duration::from_secs(40), async {
            loop {
                if let Some(end) = self.buffer.find("\n\n") {
                    let frame = self.buffer[..end].to_owned();
                    self.buffer.drain(..end + 2);
                    return Ok(frame);
                }
                let chunk = self
                    .response
                    .chunk()
                    .await?
                    .context("stream ended without frame")?;
                self.buffer.push_str(from_utf8(&chunk)?);
            }
        })
        .await?
    }

    async fn hint(&mut self, scope: &str, kind: &str) -> Result<Value> {
        timeout(Duration::from_secs(10), async {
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
                if body["scope"] == scope
                    && body["kinds"].as_array().unwrap().contains(&json!(kind))
                {
                    return Ok(body);
                }
            }
        })
        .await
        .with_context(|| format!("waiting for {scope}/{kind}"))?
    }
}

async fn events(server: &Server, tokens: &Value, path: &str) -> Result<Events> {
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

fn hint_body(frame: &str) -> Result<Value> {
    Ok(serde_json::from_str(
        frame
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .context("missing SSE data")?,
    )?)
}

async fn recover_unsent(server: &Server, tokens: &Value, stream: &mut Events) -> Result<()> {
    let namespace: Value = browser_get(server, tokens, "/v1/namespaces/team")
        .await?
        .error_for_status()?
        .json()
        .await?;
    let tenant = Uuid::parse_str(namespace["id"].as_str().unwrap())?;
    let database = server.open_database().await;
    let insert = Query::insert()
        .into_table(Alias::new("live_outbox"))
        .columns(
            [
                "id",
                "scope_kind",
                "tenant_id",
                "scope_id",
                "kinds",
                "created_at",
            ]
            .map(Alias::new),
        )
        .values_panic([
            Expr::val(Uuid::now_v7()),
            Expr::val("tenant"),
            Expr::val(tenant),
            Expr::val(Option::<Uuid>::None),
            Expr::val(json!(["recovered"])),
            Expr::val((Utc::now() - TimeDelta::seconds(2)).fixed_offset()),
        ])
        .to_owned();
    database.execute(&insert).await?;
    timeout(Duration::from_secs(3), stream.hint("tenant", "recovered")).await??;
    database.close().await?;
    Ok(())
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
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        ensure!(Instant::now() < deadline, "tenant sentinel did not arrive");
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
        }
    }
    Ok(())
}
