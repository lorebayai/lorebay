use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_ok, create_space, decode_claims,
    list_page, namespace_path, namespace_space_path, request,
};
use crate::live::events;
use crate::tasks::helpers::{create, plan};

#[tokio::test]
async fn activity_release_opens_space_feed_and_keeps_namespace_feed_closed() {
    let server = Server::configured(|settings| settings["release"]["feed"] = json!(false)).await;
    let owner = server.tokens().await;
    let space = create_space(&server, &owner, "Field research").await;
    let path = namespace_path("/feed");
    assert_eq!(space["held"], false);
    assert_problem(
        request(&server, &owner, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let activity = list_page(&server, &owner, &path, &[("space", "field-research")]).await;
    assert_eq!(
        activity["space"],
        json!({"id":space["id"], "slug":"field-research", "name":"Field research"})
    );
    assert_eq!(activity["total"], 0);
    assert_eq!(activity["items"], json!([]));
    assert!(activity["next_before"].is_null());
    assert_problem(
        request(
            &server,
            &owner,
            Method::GET,
            &format!("{path}?space=field-research&kind=results&kind=unknown"),
            Value::Null,
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let cards = vec!["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"; 101].join(",");
    for (suffix, status, code) in [
        (
            "&limit=abc",
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        ),
        ("", StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    ] {
        assert_problem(
            request(
                &server,
                &owner,
                Method::GET,
                &format!("{path}?space=field-research&cards={cards}{suffix}"),
                Value::Null,
            )
            .await,
            status,
            code,
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn default_release_opens_both_namespace_and_space_feed_reads() {
    let server = Server::configured(|_| {}).await;
    let owner = server.tokens().await;
    let space = create_space(&server, &owner, "Field research").await;
    let path = namespace_path("/feed");
    let feed = list_page(&server, &owner, &path, &[]).await;
    assert!(feed["space"].is_null());
    let filtered = list_page(&server, &owner, &path, &[("space", "field-research")]).await;
    assert_eq!(filtered["space"]["id"], space["id"]);
    server.stop().await;
}

#[tokio::test]
async fn seen_state_off_returns_feature_unsupported() {
    let server =
        Server::configured(|settings| settings["release"]["seen_state"] = json!(false)).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let path = "/v1/namespaces/team/since-you-looked?read=changed_spaces";
    let response = internal_seen(&server, &browser, path).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    for path in [
        "/v1/namespaces/team/mark-seen",
        "/v1/namespaces/team/spaces/team/mark-seen",
    ] {
        assert_problem(
            internal_mark(&server, &browser, path, json!({})).await,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn seen_state_is_internal_and_browser_only() {
    let server = Server::configured(|_| {}).await;
    let cli = server.tokens().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let agent = server.authorize_agent("Research agent").await.tokens;
    let public = namespace_path("/since-you-looked?read=changed_spaces");
    let path = concat!(
        "/v1/namespaces/team/since-you-looked?read=changed_spaces",
        "&spaces=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    );
    assert_problem(
        request(&server, &cli, Method::GET, &public, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for (tokens, query) in [
        (&cli, "/v1/namespaces/team/since-you-looked?read=unknown"),
        (&agent, path),
    ] {
        let reply = assert_problem(
            internal_seen(&server, tokens, query).await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
        assert!(reply.get("exit_code").is_none());
        let base = reqwest::Url::parse(&server.api_base()).unwrap();
        let host = &base[url::Position::BeforeHost..url::Position::AfterPort];
        assert_eq!(
            reply["detail"],
            format!("This runs only in a browser signed in to {host}.")
        );
    }
    assert_mark_callers(&server, &cli, &agent).await;
    let response = internal_seen(&server, &browser, path).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(
        response
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        json!({"items":[], "next_cursor":null})
    );
    assert_seen_validation(&server, &browser).await;
    server.stop().await;
}

async fn assert_mark_callers(server: &Server, cli: &Value, agent: &Value) {
    for suffix in ["/mark-seen", "/spaces/team/mark-seen"] {
        let path = namespace_path(suffix);
        assert_problem(
            request(server, cli, Method::POST, &path, json!({})).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
        for tokens in [cli, agent] {
            assert_problem(
                internal_mark(server, tokens, &path, json!({})).await,
                StatusCode::FORBIDDEN,
                "caller.browser_only",
            )
            .await;
        }
    }
}

async fn assert_seen_validation(server: &Server, browser: &Value) {
    for query in [
        "read=counts&mutes=show",
        "read=unseen_cards&mutes=invalid",
        "read=counts&bars=9",
        "read=changed_spaces&cursor=a&spaces=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        "read=counts&read=halos",
        "read=halos&ids=invalid",
    ] {
        let path = format!("/v1/namespaces/team/since-you-looked?{query}");
        assert_problem(
            internal_seen(server, browser, &path).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let repeated = "/v1/namespaces/team/since-you-looked?read=counts&kind=results&kind=knowledge";
    let response = internal_seen(server, browser, repeated).await;
    assert_eq!(
        response
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["total"],
        0
    );
}

async fn internal_seen(server: &Server, tokens: &Value, path: &str) -> reqwest::Response {
    server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn mark_seen_refreshes_display_state_across_browser_sessions() -> anyhow::Result<()> {
    let server = Server::configured(|_| {}).await;
    let cli = server.tokens().await;
    let space = create_space(&server, &cli, "Team").await;
    let agent = server.authorize_agent("Research agent").await.tokens;
    let id = space["id"].as_str().unwrap();
    let parent = create(&server, &agent, id, "Parent").await;
    let task = plan(&server, &agent, &parent, "Claimable").await;
    let task = task["task_id"].as_str().unwrap();
    let path = namespace_space_path(id);
    let first = create_password_session_ok(&server, DEVICE_A).await;
    let second = create_password_session_ok(&server, DEVICE_A).await;
    let mut peer = events(&server, &second, &format!("{path}/changes")).await?;
    request(
        &server,
        &agent,
        Method::POST,
        &format!("{path}/tasks/{task}/claim"),
        Value::Null,
    )
    .await
    .error_for_status()?;
    let halos = namespace_path(&format!("/since-you-looked?read=halos&ids={task}"));
    await_unseen_task(&server, &second, &halos, task).await?;
    let account: Uuid = decode_claims(first["access_token"].as_str().unwrap())["sub"]
        .as_str()
        .unwrap()
        .parse()?;
    let database = server.open_database().await;
    let before = lorebay_auth::display_revisions_in(&database, &[account]).await?[&account];
    let mark = json!({"mark":{"kind":"records","records":[task]}});
    let route = format!("{path}/mark-seen");
    for marked in [1, 0] {
        let reply: Value = internal_mark(&server, &first, &route, mark.clone())
            .await
            .error_for_status()?
            .json()
            .await?;
        assert_eq!(reply, json!({"outcome":"done","marked":marked}));
    }
    assert_eq!(
        peer.hint("person", "feed").await?["kinds"],
        json!(["display", "feed"])
    );
    assert_eq!(
        lorebay_auth::display_revisions_in(&database, &[account]).await?[&account],
        before + 1
    );
    let state: Value = internal_seen(&server, &second, &halos)
        .await
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(state, json!({"items":[]}));
    database.close().await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn create_home_layout_raises_display_revision() -> anyhow::Result<()> {
    let server = Server::configured(|_| {}).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let token = browser["access_token"].as_str().unwrap();
    let account: Uuid = decode_claims(token)["sub"].as_str().unwrap().parse()?;
    let database = server.open_database().await;
    let before = lorebay_auth::display_revisions_in(&database, &[account]).await?[&account];

    server
        .internal(Method::POST, &namespace_path("/home/layout"), "127.0.0.1")
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;

    assert_eq!(
        lorebay_auth::display_revisions_in(&database, &[account]).await?[&account],
        before + 1
    );
    database.close().await?;
    server.stop().await;
    Ok(())
}

async fn await_unseen_task(
    server: &Server,
    browser: &Value,
    halos: &str,
    task: &str,
) -> anyhow::Result<()> {
    // Another scenario's transaction on the shared Postgres server can hold back catch-up projection.
    timeout(Duration::from_secs(60), async {
        loop {
            let state: Value = internal_seen(server, browser, halos)
                .await
                .error_for_status()?
                .json()
                .await?;
            if state["items"] == json!([{"id":task,"count":1}]) {
                return Ok::<(), reqwest::Error>(());
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await??;
    Ok(())
}

async fn internal_mark(server: &Server, tokens: &Value, path: &str, body: Value) -> Response {
    server
        .internal(Method::POST, path, "127.0.0.1")
        .header("Idempotency-Key", "this route ignores the key")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}
