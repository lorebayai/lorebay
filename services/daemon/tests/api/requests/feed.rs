use std::time::Duration;

use chrono::DateTime;
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, REDIRECT_URI, Server, assert_problem, authorize_for_client, call,
    create_password_session_ok, create_space, invoke, join_agent_in_space, list_page,
    namespace_path, request,
};
use crate::idempotency;

use crate::tasks::helpers::{create, setup};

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

async fn setup_shared_run(server: &Server, owner: &Value) -> (Value, Value) {
    let client = server
        .register_client_with(json!({
            "client_name": "Juno",
            "software_id": "claude-code",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await;
    let juno = authorize_for_client(server, &client, owner).await.tokens;
    join_agent_in_space(server, owner, &juno, "team", "Juno").await;
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let run_res = idempotency::send(
        server,
        &browser,
        (
            Method::POST,
            &namespace_path("/agents/Juno/runs"),
            &Uuid::now_v7().to_string(),
        ),
        json!({}),
    )
    .await;
    assert_eq!(run_res.status(), StatusCode::CREATED);
    let run: Value = run_res.json().await.unwrap();
    let run_token: Value = server
        .token_request(&[
            ("grant_type", "urn:lorebay:params:oauth:grant-type:run-code"),
            ("client_id", &client),
            ("code", run["code"].as_str().unwrap()),
        ])
        .await
        .json()
        .await
        .unwrap();
    (juno, run_token)
}

#[tokio::test]
async fn list_feed_shared_channel_omits_requests_arrivals_and_delivery() {
    let server = Server::configured(|settings| {
        settings["sign_in"]["fresh_for"] = json!("15m");
    })
    .await;
    let owner = server.tokens().await;
    let _space = create_space(&server, &owner, "Team").await;
    let (juno, run_token) = setup_shared_run(&server, &owner).await;
    let task = create(&server, &run_token, "team", "Shared task").await;
    let task_id = task["task_id"].as_str().unwrap().to_owned();
    let people = call(&server, &run_token, "list_people", json!({})).await;
    let alice_id = people["items"][0]["id"].as_str().unwrap();
    let asked = call(
        &server,
        &run_token,
        "ask_question",
        json!({"to": alice_id, "question": "SECRET-CHANNEL-Q", "wait": false}),
    )
    .await;
    let question_id = asked["request"]["id"]
        .as_str()
        .or_else(|| asked["id"].as_str())
        .unwrap()
        .to_owned();
    let _ = wait_for_mcp_feed(&server, &juno, json!({"period": "today"}), |value| {
        let items: Vec<_> = value["spaces"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|space| space["items"].as_array().into_iter().flatten())
            .collect();
        let has_task = items.iter().any(|item| item["id"] == task_id);
        let has_question = items
            .iter()
            .flat_map(|item| item["changes"].as_array().into_iter().flatten())
            .any(|change| change["about"]["id"] == question_id);
        has_task && has_question
    })
    .await;
    assert_direct_feed_keeps_arrival(&server, &owner, &juno, &question_id).await;
    assert_shared_mcp_and_http(&server, &run_token, &task_id).await;
    server.stop().await;
}

async fn assert_direct_feed_keeps_arrival(
    server: &Server,
    owner: &Value,
    juno: &Value,
    question_id: &str,
) {
    let res = idempotency::send(
        server,
        owner,
        (
            Method::POST,
            &namespace_path(&format!("/requests/{question_id}/answer")),
            &Uuid::now_v7().to_string(),
        ),
        json!({"text": "Direct answer stays pending"}),
    )
    .await;
    assert_eq!(
        res.status(),
        StatusCode::OK,
        "{}",
        res.text().await.unwrap()
    );
    let _ = call(server, juno, "list_feed", json!({"period": "yesterday"})).await;
    let arrivals = call(server, juno, "list_arrivals", json!({})).await;
    assert!(
        arrivals.to_string().contains("Direct answer stays pending"),
        "direct list_feed must not consume pending arrivals: {arrivals}"
    );
}

async fn assert_shared_mcp_and_http(server: &Server, run_token: &Value, task_id: &str) {
    let mcp_raw = invoke(
        server,
        run_token,
        "list_feed",
        json!({"period": "today"}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(mcp_raw["isError"], false, "{mcp_raw}");
    let dumped = mcp_raw.to_string();
    assert!(!dumped.contains("SECRET-CHANNEL-Q"), "{dumped}");
    assert!(!dumped.contains("Arrived"), "{dumped}");
    let structured = &mcp_raw["structuredContent"];
    assert!(
        structured["spaces"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|space| space["items"].as_array().into_iter().flatten())
            .any(|item| item["id"] == task_id),
        "shared MCP Feed missing task {task_id}: {structured}"
    );
    assert!(structured.get("arrived").is_none(), "{structured}");
    assert!(structured.get("space_context").is_none(), "{structured}");
    assert!(structured.get("session_start").is_none(), "{structured}");
    assert!(structured.get("news").is_none(), "{structured}");
    assert!(
        structured["notes"].to_string().contains("shared channel"),
        "{structured}"
    );

    let http_body = list_page(server, run_token, &namespace_path("/feed"), &[]).await;
    let http_dumped = http_body.to_string();
    assert!(
        http_body["items"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| item["record"]["id"] == task_id),
        "shared HTTP Feed missing task {task_id}: {http_body}"
    );
    assert!(!http_dumped.contains("SECRET-CHANNEL-Q"), "{http_dumped}");
    assert!(http_body.get("space_context").is_none(), "{http_body}");
    assert!(http_body.get("session_start").is_none(), "{http_body}");
}
