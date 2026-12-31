use std::time::Duration;

use chrono::DateTime;
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, assert_problem, call, create_password_session_ok, namespace_path, request,
};

use crate::tasks::helpers::setup;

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

async fn wait_for_mcp_feed(
    server: &Server,
    agent: &Value,
    args: Value,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    timeout(Duration::from_secs(60), async {
        loop {
            let answer = call(server, agent, "list_feed", args.clone()).await;
            if ready(&answer) {
                return answer;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for list_feed projection")
}

#[tokio::test]
async fn list_feed_returns_folded_goal_task_changes_oldest_first() {
    let (server, owner, agent) = setup().await;
    let goal = request(
        &server,
        &owner,
        Method::POST,
        &namespace_path("/spaces/team/goals"),
        json!({"title":"Release", "outcome":"Ship the release",
            "checks":[{"wording":"Published"}], "due":"2099-12-31"}),
    )
    .await;
    assert_eq!(goal.status(), StatusCode::CREATED);
    let goal: Value = goal.json().await.unwrap();
    let task = call(
        &server,
        &agent,
        "start_task",
        json!({"goal_id":goal["id"], "space_id":goal["space"]["id"], "title":"Publish"}),
    )
    .await;
    let task_id = &task["task_id"];
    let period = json!({"period":"2020-01-01"});
    wait_for_mcp_feed(&server, &agent, period.clone(), |feed| {
        goal_changes(feed, &goal["id"]).any(|change| &change["about"]["id"] == task_id)
    })
    .await;
    date_goal_task_start(&server, goal["id"].as_str().unwrap()).await;

    let headline = "Release published";
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task_id, "state":"done", "result":{"headline":headline}}),
    )
    .await;
    let feed = wait_for_mcp_feed(&server, &agent, period, |feed| {
        goal_changes(feed, &goal["id"]).any(|change| {
            change["what"]
                .as_str()
                .unwrap_or_default()
                .contains(headline)
        })
    })
    .await;
    let task_changes: Vec<_> = goal_changes(&feed, &goal["id"])
        .filter(|change| &change["about"]["id"] == task_id)
        .collect();
    assert_eq!(task_changes.len(), 2, "{feed}");
    let first_at = task_changes[0]["at"].as_str().unwrap();
    assert!(first_at.starts_with("2020-01-01"), "{feed}");
    assert_eq!(task_changes[1]["about"]["kind"], "task");
    server.stop().await;
}

fn goal_changes<'a>(feed: &'a Value, goal: &'a Value) -> impl Iterator<Item = &'a Value> {
    feed["spaces"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|space| space["items"].as_array().into_iter().flatten())
        .filter(move |item| &item["id"] == goal)
        .flat_map(|item| item["changes"].as_array().into_iter().flatten())
}

async fn date_goal_task_start(server: &Server, goal_id: &str) {
    let database = server.open_database().await;
    let goal_id = Uuid::parse_str(goal_id).unwrap();
    let time = DateTime::parse_from_rfc3339("2020-01-01T12:00:00Z").unwrap();
    // The API sets event times itself, so seed a start time that cannot tie with delivery.
    let result = database
        .execute(
            &Query::update()
                .table(Alias::new("indexed_change"))
                .value(Alias::new("event_time"), time)
                .and_where(Expr::col(Alias::new("goal_id")).eq(goal_id))
                .and_where(Expr::col(Alias::new("subkind")).eq("task_started"))
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(result.rows_affected(), 1);
    database.close().await.unwrap();
}
