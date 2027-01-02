use std::time::Duration;

use chrono::DateTime;
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, assert_problem, call, create_password_session_for,
    create_password_session_ok, login, namespace_path, namespace_space_path, request, web_response,
};

use super::request_emails::add_member;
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

async fn mute_write(
    server: &Server,
    tokens: &Value,
    (method, path, internal): (Method, &str, bool),
    body: Option<Value>,
    idempotency_key: &str,
) -> Response {
    let mut req = if internal {
        server.internal(method, path, "127.0.0.1")
    } else {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .request(method, format!("{}{path}", server.api_base()))
    }
    .bearer_auth(tokens["access_token"].as_str().unwrap())
    .header("Idempotency-Key", idempotency_key);
    if let Some(body) = body {
        req = req.json(&body);
    }
    req.send().await.unwrap()
}

#[tokio::test]
async fn feed_mutes_routes_enforce_callers_tokens_and_idempotency() {
    let server = Server::configured(|_| {}).await;
    let cli = server.tokens().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let agent = server.authorize_agent("Muted researcher").await.tokens;
    let (agent_id, ops_goal_id, sales_goal_id) = seed_mute_targets(&server, &cli).await;
    assert_mute_agent_and_readonly(&server, &browser, &agent, &agent_id).await;
    let mute_id = assert_mute_idempotency(&server, &cli, &browser, &agent_id).await;
    assert_mute_space_token(
        &server,
        &browser,
        (&agent_id, &mute_id, &ops_goal_id, &sales_goal_id),
    )
    .await;
    assert_mute_delete(&server, &browser, &mute_id).await;
    server.stop().await;
}

async fn seed_mute_targets(server: &Server, cli: &Value) -> (String, String, String) {
    let agents: Value = request(
        server,
        cli,
        Method::GET,
        "/v1/namespaces/team/agents",
        Value::Null,
    )
    .await
    .json()
    .await
    .unwrap();
    let agent_id = agents["items"][0]["id"].as_str().unwrap().to_owned();
    for name in ["Team", "Sales"] {
        let created = request(
            server,
            cli,
            Method::POST,
            "/v1/namespaces/team/spaces",
            json!({"name": name}),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
    }
    let goal_body = |title: &str| {
        json!({
            "title": title,
            "outcome": "Usable",
            "checks": [{"wording": "Works"}],
            "due": "2099-12-31"
        })
    };
    let ops_goal: Value = request(
        server,
        cli,
        Method::POST,
        "/v1/namespaces/team/spaces/team/goals",
        goal_body("Team Goal"),
    )
    .await
    .json()
    .await
    .unwrap();
    let sales_goal: Value = request(
        server,
        cli,
        Method::POST,
        "/v1/namespaces/team/spaces/sales/goals",
        goal_body("Sales Goal"),
    )
    .await
    .json()
    .await
    .unwrap();
    (
        agent_id,
        ops_goal["id"].as_str().unwrap().to_owned(),
        sales_goal["id"].as_str().unwrap().to_owned(),
    )
}

async fn assert_mute_agent_and_readonly(
    server: &Server,
    browser: &Value,
    agent: &Value,
    agent_id: &str,
) {
    let agent_list = request(
        server,
        agent,
        Method::GET,
        "/v1/namespaces/team/feed/mutes",
        Value::Null,
    )
    .await;
    assert_problem(agent_list, StatusCode::FORBIDDEN, "caller.person_only").await;
    let agent_add = mute_write(
        server,
        agent,
        (Method::POST, "/v1/namespaces/team/feed/mutes", false),
        Some(json!({"agent": agent_id})),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_eq!(agent_add.status(), StatusCode::FORBIDDEN);
    let problem: Value = agent_add.json().await.unwrap();
    assert_eq!(problem["code"], "caller.person_only");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("lorebay feed runs only as a person")
    );

    let ro: Value = server
        .internal(Method::POST, "/v1/namespaces/team/tokens", "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"name": "ro-bot"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ro_bearer = json!({"access_token": ro["secret"]});
    let ro_get = request(
        server,
        &ro_bearer,
        Method::GET,
        "/v1/namespaces/team/feed/mutes",
        Value::Null,
    )
    .await;
    assert_eq!(ro_get.status(), StatusCode::OK);
    let ro_post = mute_write(
        server,
        &ro_bearer,
        (Method::POST, "/v1/namespaces/team/feed/mutes", false),
        Some(json!({"agent": agent_id})),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_problem(ro_post, StatusCode::FORBIDDEN, "token.read_only").await;
}

async fn assert_mute_idempotency(
    server: &Server,
    cli: &Value,
    browser: &Value,
    agent_id: &str,
) -> String {
    let key = Uuid::now_v7().to_string();
    let created = mute_write(
        server,
        cli,
        (Method::POST, "/v1/namespaces/team/feed/mutes", false),
        Some(json!({"agent": agent_id})),
        &key,
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created_body: Value = created.json().await.unwrap();
    assert_eq!(created_body["outcome"], "done");
    assert_eq!(created_body["target"]["kind"], "agent");
    assert_eq!(created_body["target"]["id"], agent_id);

    let replayed = mute_write(
        server,
        cli,
        (Method::POST, "/v1/namespaces/team/feed/mutes", false),
        Some(json!({"agent": agent_id})),
        &key,
    )
    .await;
    assert_eq!(replayed.status(), StatusCode::CREATED);
    assert_eq!(
        replayed.json::<Value>().await.unwrap()["id"],
        created_body["id"]
    );

    let repeat_new_key = mute_write(
        server,
        browser,
        (Method::POST, "/v1/namespaces/team/feed/mutes", true),
        Some(json!({"agent": agent_id})),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_eq!(repeat_new_key.status(), StatusCode::OK);
    assert_eq!(
        repeat_new_key.json::<Value>().await.unwrap()["id"],
        created_body["id"]
    );
    created_body["id"].as_str().unwrap().to_owned()
}

async fn assert_mute_space_token(
    server: &Server,
    browser: &Value,
    (agent_id, agent_mute_id, ops_goal_id, sales_goal_id): (&str, &str, &str, &str),
) {
    let space_tok: Value = server
        .internal(Method::POST, "/v1/namespaces/team/tokens", "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"name": "team-bot", "can": "read-write", "space": "team"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let space_bearer = json!({"access_token": space_tok["secret"]});
    for payload in [json!({"agent": agent_id}), json!({"goal": sales_goal_id})] {
        let refused = mute_write(
            server,
            &space_bearer,
            (Method::POST, "/v1/namespaces/team/feed/mutes", false),
            Some(payload),
            &Uuid::now_v7().to_string(),
        )
        .await;
        assert_problem(refused, StatusCode::FORBIDDEN, "token.space_only").await;
    }
    let space_goal_mute = mute_write(
        server,
        &space_bearer,
        (Method::POST, "/v1/namespaces/team/feed/mutes", false),
        Some(json!({"goal": ops_goal_id})),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_eq!(space_goal_mute.status(), StatusCode::CREATED);
    let space_goal_body: Value = space_goal_mute.json().await.unwrap();
    let space_list: Value = request(
        server,
        &space_bearer,
        Method::GET,
        "/v1/namespaces/team/feed/mutes",
        Value::Null,
    )
    .await
    .json()
    .await
    .unwrap();
    let item = &space_list["items"][0];
    assert_eq!(space_list["items"].as_array().unwrap().len(), 1);
    assert_eq!(item["target"]["id"], ops_goal_id);
    assert_eq!(item["target"]["space"], space_goal_body["target"]["space"]);
    let ops_mute_id = space_goal_body["id"].as_str().unwrap();
    let ids = (agent_mute_id, sales_goal_id, ops_mute_id);
    assert_mute_space_token_delete(server, browser, &space_bearer, ids).await;
}

async fn assert_mute_space_token_delete(
    server: &Server,
    browser: &Value,
    space_bearer: &Value,
    (agent_mute_id, sales_goal_id, ops_mute_id): (&str, &str, &str),
) {
    let sales_goal_mute: Value = mute_write(
        server,
        browser,
        (Method::POST, "/v1/namespaces/team/feed/mutes", true),
        Some(json!({"goal": sales_goal_id})),
        &Uuid::now_v7().to_string(),
    )
    .await
    .json()
    .await
    .unwrap();
    let sales_mute_id = sales_goal_mute["id"].as_str().unwrap();
    for forbidden_id in [agent_mute_id, sales_mute_id] {
        let del_path = format!("/v1/namespaces/team/feed/mutes/{forbidden_id}");
        let refused = mute_write(
            server,
            space_bearer,
            (Method::DELETE, &del_path, false),
            None,
            &Uuid::now_v7().to_string(),
        )
        .await;
        assert_problem(refused, StatusCode::FORBIDDEN, "token.space_only").await;
    }

    let ops_del_path = format!("/v1/namespaces/team/feed/mutes/{ops_mute_id}");
    let del_key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let res = mute_write(
            server,
            space_bearer,
            (Method::DELETE, &ops_del_path, false),
            None,
            &del_key,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.json::<Value>().await.unwrap()["outcome"], "done");
    }

    let after_list: Value = request(
        server,
        space_bearer,
        Method::GET,
        "/v1/namespaces/team/feed/mutes",
        Value::Null,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(after_list["items"].as_array().unwrap().len(), 0);
}

async fn assert_mute_delete(server: &Server, browser: &Value, mute_id: &str) {
    let del_path = format!("/v1/namespaces/team/feed/mutes/{mute_id}");
    let del_key = Uuid::now_v7().to_string();
    let remove = mute_write(
        server,
        browser,
        (Method::DELETE, &del_path, true),
        None,
        &del_key,
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    assert_eq!(remove.json::<Value>().await.unwrap()["outcome"], "done");

    let same_ns_replay = mute_write(
        server,
        browser,
        (Method::DELETE, &del_path, true),
        None,
        &del_key,
    )
    .await;
    assert_eq!(same_ns_replay.status(), StatusCode::OK);
    assert_eq!(
        same_ns_replay.json::<Value>().await.unwrap()["outcome"],
        "done"
    );

    let wrong_ns_path = format!("/v1/namespaces/missing/feed/mutes/{mute_id}");
    let wrong_ns_replay = mute_write(
        server,
        browser,
        (Method::DELETE, &wrong_ns_path, true),
        None,
        &del_key,
    )
    .await;
    assert_problem(wrong_ns_replay, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn wait_for_web_feed(
    server: &Server,
    browser: &Value,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    timeout(Duration::from_secs(60), async {
        loop {
            let response = web_response(server, browser, "/v1/namespaces/team/feed", &[]).await;
            assert_eq!(response.status(), StatusCode::OK);
            let page: Value = response.json().await.unwrap();
            if ready(&page) {
                return page;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for web feed projection")
}

fn feed_lines(page: &Value) -> Vec<&Value> {
    fn walk<'a>(lines: &'a [Value], out: &mut Vec<&'a Value>) {
        for line in lines {
            out.push(line);
            if let Some(folded) = line["folded"].as_array() {
                walk(folded, out);
            }
        }
    }
    let mut out = Vec::new();
    for card in page["items"].as_array().into_iter().flatten() {
        if let Some(lines) = card["lines"].as_array() {
            walk(lines, &mut out);
        }
    }
    out
}

#[tokio::test]
async fn web_feed_carries_structured_ask_failure_handover_and_measure_facts() {
    let (server, owner, agent) = setup().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let bob_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob = login(&server, "bob").await;
    seed_web_feed_events(&server, &owner, &agent, (&bob_web, &bob)).await;
    let page = wait_for_web_feed(&server, &browser, |page| {
        let lines = feed_lines(page);
        lines.iter().any(|l| {
            l["kind"] == "request_opened"
                && l["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("Which region?"))
        }) && lines.iter().any(|l| l["counts"]["task_failed"] == 1)
            && lines.iter().any(|l| l["counts"]["goal_passed_on"] == 1)
            && lines.iter().any(|l| l["counts"]["check_reading"] == 2)
    })
    .await;
    assert_web_feed_facts(&feed_lines(&page));
    server.stop().await;
}

async fn seed_web_feed_events(
    server: &Server,
    owner: &Value,
    agent: &Value,
    (bob_web, bob): (&Value, &Value),
) {
    let goals = format!("{}/goals", namespace_space_path("team"));
    let goal = request(
        server,
        owner,
        Method::POST,
        &goals,
        json!({
            "title": "Fast home",
            "outcome": "Open fast",
            "checks": [{"kind": "target", "target": {
                "name": "Opens in", "unit": "ms", "direction": "at_most",
                "baseline": 180.0, "target": 120.0
            }}],
            "due": "2099-12-31"
        }),
    )
    .await;
    assert_eq!(goal.status(), StatusCode::CREATED);
    let outsider = web_response(server, bob_web, "/v1/namespaces/team/feed", &[]).await;
    assert_eq!(outsider.status(), StatusCode::OK);
    assert_eq!(outsider.json::<Value>().await.unwrap()["items"], json!([]));
    seed_ask_and_failed_task(server, agent).await;
    seed_readings_and_handover(server, owner, bob, &goals).await;
}

async fn seed_ask_and_failed_task(server: &Server, agent: &Value) {
    call(
        server,
        agent,
        "ask_question",
        json!({"space_id": server.space_id(), "question": "Which region?"}),
    )
    .await;
    let task = call(
        server,
        agent,
        "start_task",
        json!({"space_id": server.space_id(), "title": "Check deploy"}),
    )
    .await;
    let finish = format!(
        "{}/tasks/{}/finish",
        namespace_space_path("team"),
        task["task_id"].as_str().unwrap()
    );
    let failed = request(
        server,
        agent,
        Method::POST,
        &finish,
        json!({
            "state": "failed",
            "reason": "Route unavailable",
            "tried": "Checked access",
            "needs": "Review",
            "next": "Choose another route"
        }),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::OK);
}

async fn seed_readings_and_handover(server: &Server, owner: &Value, bob: &Value, goals: &str) {
    for value in [150.0, 115.0] {
        let res = request(
            server,
            owner,
            Method::POST,
            &format!("{goals}/G-1/checks/C-1/findings"),
            json!({"reading": {"value": value, "unit": "ms"}, "evidence": "https://ci.example.com/1", "wording_version": 1}),
        )
        .await;
        assert_eq!(res.status(), StatusCode::CREATED);
    }
    add_member(server, owner, "team", "bob", "contributor")
        .await
        .unwrap();
    assert_eq!(
        request(
            server,
            owner,
            Method::POST,
            &format!("{goals}/G-1/offer"),
            json!({"to": "bob"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        request(
            server,
            bob,
            Method::POST,
            &format!("{goals}/G-1/accept"),
            json!({})
        )
        .await
        .status(),
        StatusCode::OK
    );
}

fn assert_web_feed_facts(lines: &[&Value]) {
    let ask = lines
        .iter()
        .find(|l| {
            l["kind"] == "request_opened"
                && l["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("Which region?"))
        })
        .unwrap();
    assert_eq!(ask["request"]["kind"], "question");
    assert_eq!(ask["request"]["question"], "Which region?");

    let failed = lines
        .iter()
        .find(|l| l["counts"]["task_failed"] == 1)
        .unwrap();
    assert_eq!(failed["failure_reason"], "Route unavailable");
    assert_eq!(failed["actor"]["kind"], "agent");

    let passed_on = lines
        .iter()
        .find(|l| l["counts"]["goal_passed_on"] == 1)
        .unwrap();
    assert_eq!(passed_on["from"]["name"], "alice");
    assert_eq!(passed_on["to"]["name"], "bob");

    let folded = lines
        .iter()
        .find(|l| l["counts"]["check_reading"] == 2)
        .unwrap();
    assert_eq!(folded["kind"], "fold");
    assert_eq!(folded["measure"]["reading"]["value"], 115.0);
    assert_eq!(folded["measure"]["reading"]["meets_target"], true);
    assert_eq!(folded["measure"]["target"]["baseline"], 180.0);
    assert_eq!(folded["measure"]["target"]["target"], 120.0);
    assert_eq!(folded["measure"]["target"]["direction"], "at_most");
    let children = folded["folded"].as_array().unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(children[0]["measure"]["reading"]["value"], 115.0);
    assert_eq!(children[1]["measure"]["reading"]["value"], 150.0);

    let generic_fold = lines
        .iter()
        .find(|l| l["kind"] == "fold" && l["counts"].get("check_reading").is_none())
        .unwrap();
    assert!(generic_fold.get("measure").is_none());
    assert!(generic_fold.get("from").is_none());
    assert!(generic_fold.get("to").is_none());
    assert!(generic_fold.get("failure_reason").is_none());
}
