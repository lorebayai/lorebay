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
    peer.feed_change().await?;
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

async fn wait_for_mcp_feed(
    server: &Server,
    agent: &Value,
    args: Value,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    timeout(Duration::from_secs(60), async {
        loop {
            let answer = crate::helpers::call(server, agent, "list_feed", args.clone()).await;
            if ready(&answer) {
                return answer;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for list_feed projection")
}

async fn join_harbor_two_spaces(server: &Server, owner: &Value) -> (Value, Value, Value) {
    let alpha = create_space(server, owner, "Alpha").await;
    let beta = create_space(server, owner, "Beta").await;
    let client = server.register_client("Harbor").await;
    let agent = crate::helpers::authorize_for_client(server, &client, owner)
        .await
        .tokens;
    crate::helpers::join_agent_in_space(server, owner, &agent, "alpha", "Harbor").await;
    crate::helpers::join_agent_in_space(server, owner, &agent, "beta", "Harbor").await;
    (alpha, beta, agent)
}

#[tokio::test]
async fn list_feed_mcp_groups_spaces_names_person_dates_and_other_spaces() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    let (alpha, beta, agent) = join_harbor_two_spaces(&server, &owner).await;
    let _gamma = create_space(&server, &owner, "Gamma").await;
    assert_empty_and_scoped_feed(&server, &agent, &alpha).await;
    let _ = create(&server, &agent, "alpha", "Task A").await;
    let _ = create(&server, &agent, "beta", "Task B").await;
    let answer = wait_for_mcp_feed(&server, &agent, json!({"period": "today"}), |value| {
        let dump = value.to_string();
        value["spaces"].as_array().is_some_and(|s| s.len() == 2)
            && dump.contains("Task A")
            && dump.contains("Task B")
    })
    .await;
    assert_grouped_answer(&answer, &alpha, &beta);
    server.stop().await;
}

async fn assert_empty_and_scoped_feed(server: &Server, agent: &Value, alpha: &Value) {
    let empty =
        crate::helpers::call(server, agent, "list_feed", json!({"period": "yesterday"})).await;
    assert_eq!(empty["time_zone"], "UTC");
    assert!(empty["from"].is_string() && empty["to"].is_string());
    assert_eq!(empty["other_spaces"], true, "{empty}");
    let notes = empty["notes"].to_string();
    assert!(notes.contains("Nothing happened in this period"), "{notes}");
    assert!(notes.contains("has other spaces here"), "{notes}");
    let scoped = crate::helpers::call(
        server,
        agent,
        "list_feed",
        json!({"period": "yesterday", "space_id": alpha["id"]}),
    )
    .await;
    assert_eq!(scoped["filtered_space_id"], alpha["id"]);
    assert_eq!(scoped["spaces"], json!([]));
}

fn assert_grouped_answer(answer: &Value, alpha: &Value, beta: &Value) {
    assert!(answer["organization_id"].is_string());
    assert!(answer["person_id"].is_string());
    assert_eq!(answer["other_spaces"], true);
    let change = &answer["spaces"][0]["items"][0]["changes"][0];
    assert_eq!(change["who"], "Harbor");
    assert!(change["who_id"].is_string());
    assert!(change["for"].is_string());
    assert!(change["for_id"].is_string());
    let ids: Vec<_> = answer["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect();
    assert!(ids.contains(&alpha["id"]) && ids.contains(&beta["id"]));
}

#[tokio::test]
async fn list_feed_mcp_pages_with_cursor_and_counts_omitted_nested_fold_changes() {
    let server = Server::configured(|settings| {
        settings["agents"]["advanced"]["feed"]["cards"] = json!(1);
    })
    .await;
    let owner = server.tokens().await;
    let (_, _, agent) = join_harbor_two_spaces(&server, &owner).await;
    let parent = create(&server, &agent, "alpha", "Parent task").await;
    let child = seed_nested_fold_task(&server, &owner, &agent, &parent).await;
    let first = wait_for_mcp_feed(&server, &agent, json!({"period": "today"}), |value| {
        value["next_cursor"].is_string()
            && value["spaces"].as_array().is_some_and(|s| {
                s.iter().any(|sp| {
                    sp["items"].as_array().is_some_and(|i| {
                        i.iter()
                            .any(|it| it["id"] == child && it["more_changes"].as_u64() == Some(1))
                    })
                })
            })
    })
    .await;
    let item = &first["spaces"][0]["items"][0];
    let changes = item["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 5, "{first}");
    assert_eq!(item["more_changes"], 1, "{first}");
    assert!(
        first["notes"].to_string().contains("more_changes"),
        "{first}"
    );
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = crate::helpers::call(
        &server,
        &agent,
        "list_feed",
        json!({"period": "today", "cursor": cursor}),
    )
    .await;
    assert_eq!(second["spaces"].as_array().unwrap().len(), 1);
    assert_ne!(second["spaces"][0]["items"][0]["id"], item["id"]);
    server.stop().await;
}

async fn seed_nested_fold_task(
    server: &Server,
    owner: &Value,
    agent: &Value,
    parent: &Value,
) -> String {
    let tasks_url = format!("{}/tasks", namespace_space_path("alpha"));
    let created = request(
        server,
        agent,
        Method::POST,
        &tasks_url,
        json!({"title": "Nested fold task", "parent": parent["task_id"]}),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let key = created.json::<Value>().await.unwrap()["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("{tasks_url}/{key}");
    for (version, headline) in [(1, "First pass"), (2, "Second pass")] {
        post_ok(server, agent, &format!("{path}/claim"), Value::Null).await;
        let finish = json!({"state": "done", "result": {"headline": headline}});
        post_ok(server, agent, &format!("{path}/finish"), finish).await;
        let rev = list_page(server, owner, &path, &[]).await["review_revision"]
            .as_i64()
            .unwrap();
        let ret = json!({
            "version": version, "reason": "Try again", "tag": "needs_evidence", "review_revision": rev
        });
        post_ok(server, owner, &format!("{path}/return"), ret).await;
    }
    key
}

async fn post_ok(server: &Server, tokens: &Value, path: &str, body: Value) {
    let res = request(server, tokens, Method::POST, path, body).await;
    assert_eq!(
        res.status(),
        StatusCode::OK,
        "{}",
        res.text().await.unwrap()
    );
}

async fn setup_shared_run(server: &Server, owner: &Value) -> (Value, Value) {
    let client = server
        .register_client_with(json!({
            "client_name": "Juno",
            "software_id": "claude-code",
            "redirect_uris": [crate::helpers::REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await;
    let juno = crate::helpers::authorize_for_client(server, &client, owner)
        .await
        .tokens;
    crate::helpers::join_agent_in_space(server, owner, &juno, "team", "Juno").await;
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let run_res = crate::idempotency::send(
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
    let people = crate::helpers::call(&server, &run_token, "list_people", json!({})).await;
    let alice_id = people["items"][0]["id"].as_str().unwrap();
    let asked = crate::helpers::call(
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
    let res = crate::idempotency::send(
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
    let _ = crate::helpers::call(server, juno, "list_feed", json!({"period": "yesterday"})).await;
    let arrivals = crate::helpers::call(server, juno, "list_arrivals", json!({})).await;
    assert!(
        arrivals.to_string().contains("Direct answer stays pending"),
        "direct list_feed must not consume pending arrivals: {arrivals}"
    );
}

async fn assert_shared_mcp_and_http(server: &Server, run_token: &Value, task_id: &str) {
    let mcp_raw = crate::helpers::invoke(
        server,
        run_token,
        "list_feed",
        json!({"period": "today"}),
        crate::helpers::NEWEST_VERSION,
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
