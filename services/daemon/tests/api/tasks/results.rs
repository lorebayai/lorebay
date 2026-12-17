use crate::helpers::done_result;
use crate::idempotency;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, list_page, login, millis, request,
    task_key, with_millis,
};

use super::helpers::{SPACE, assert_task_space, create, read, setup, space_member, tasks_path};

#[tokio::test]
async fn change_task_keeps_draft_results_until_finish() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Versioned work").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    assert_unwritten(&server, &person, &path).await;
    let first = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"First headline","body":"First body"}}),
    )
    .await;
    assert_eq!(first["result_version"], 0);
    let second = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"body":"Body only"}}),
    )
    .await;
    assert_eq!(
        second["result"],
        json!({"headline":null,"body":"Body only"})
    );
    assert_eq!(second["result_version"], 0);
    let third = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"Third headline","body":"Third body"}}),
    )
    .await;
    assert_eq!(third["result_version"], 0);
    assert_eq!(
        list_page(&server, &person, &path, &[("include_results", "true")]).await["results"]["items"],
        json!([])
    );
    assert_result_version_malformed(&server, &agent, &task).await;
    let finished = finish_done(&server, &agent, &task, json!({"state":"done"})).await;
    assert_eq!(finished["result_version"], 1);
    assert_eq!(
        finished["result"],
        json!({"headline":"Third headline","body":"Third body","verified":[]})
    );
    let history = list_page(&server, &person, &path, &[("include_results", "true")]).await;
    assert_task_space(&server, &person, &history).await;
    assert_eq!(history["task_id"], task["task_id"]);
    assert_result_history(&history, &finished);
    server.stop().await;
}

#[tokio::test]
async fn finish_task_serializes_concurrent_finishes() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Concurrent work").await;
    let finish_path = format!(
        "{}/{}/finish",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let (left, right) = tokio::join!(
        request(
            &server,
            &agent,
            Method::POST,
            &finish_path,
            json!({"state":"done","result":{"headline":"Left"}})
        ),
        request(
            &server,
            &agent,
            Method::POST,
            &finish_path,
            json!({"state":"done","result":{"headline":"Right"}})
        )
    );
    let (success, conflict) = if left.status() == StatusCode::OK {
        (left, right)
    } else {
        (right, left)
    };
    assert_eq!(success.status(), StatusCode::OK);
    let winner = done_result(success.json::<Value>().await.unwrap());
    assert_eq!(winner["result_version"], 1);
    assert_problem(conflict, StatusCode::CONFLICT, "task.state_invalid").await;
    assert_eq!(read(&server, &person, &task_key(1)).await, winner);
    let history = list_page(
        &server,
        &person,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[("include_results", "true")],
    )
    .await["results"]
        .clone();
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(history["items"][0]["version"], 1);
    assert_eq!(history["items"][0]["result"], winner["result"]);
    server.stop().await;
}

#[tokio::test]
async fn read_task_results_checks_membership_and_history_queries() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Shared results").await;
    finish_done(
        &server,
        &agent,
        &task,
        json!({"state":"done","result":{"headline":"Shared","body":"Shared body"}}),
    )
    .await;
    let bob = login(&server, "bob").await;
    let viewer = authorize_for(&server, &bob, "Reader").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    let results = format!("{path}?include_results=true");
    assert_problem(
        request(&server, &bob, Method::GET, &results, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    space_member(&server, &person, Method::POST, "viewer").await;
    join_agent_in_space(&server, &bob, &viewer, server.space_id(), "Reader").await;
    for caller in [&bob, &viewer] {
        let history = list_page(&server, caller, &path, &[("include_results", "true")]).await;
        assert_eq!(
            history["results"]["items"][0]["result"],
            json!({"headline":"Shared","body":"Shared body","verified":[]})
        );
    }
    let task = call(
        &server,
        &viewer,
        "get_task",
        json!({
            "task_id":task["task_id"],"include_results":true
        }),
    )
    .await;
    let web =
        list_page(&server, &bob, &path, &[("include_results", "true")]).await["results"].clone();
    assert_eq!(
        (&task["results"]["items"], &task["results"]["next_cursor"]),
        (&with_millis(web["items"].clone()), &web["next_cursor"])
    );
    check_history_queries(&server, &viewer).await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_problem(
        request(&server, &viewer, Method::GET, &results, Value::Null).await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    server.stop().await;
}

fn assert_result_history(history: &Value, finished: &Value) {
    assert_eq!(
        with_millis(history["results"]["items"].clone()),
        json!([
            {"version":1,"result":finished["result"],"person":"alice","agent_name":"Research agent","agent_id":finished["agent_id"],"created_at":millis(&finished["ended_at"])}
        ])
    );
    assert_eq!(history["results"]["next_cursor"], Value::Null);
}

async fn assert_result_version_malformed(server: &Server, agent: &Value, task: &Value) {
    let task_path = format!(
        "{}/{}",
        tasks_path(),
        task["task_id"].as_str().unwrap_or_default()
    );
    let finish_path = format!("{task_path}/finish");
    for (method, target, body) in [
        (
            Method::PATCH,
            task_path.as_str(),
            json!({"result":{"headline":"Rejected"},"result_version":1}),
        ),
        (
            Method::POST,
            finish_path.as_str(),
            json!({"state":"done","result_version":1}),
        ),
    ] {
        assert_problem(
            request(server, agent, method, target, body).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
    }
}

async fn finish_done(server: &Server, agent: &Value, task: &Value, body: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/{}/finish",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let finished = done_result(response.json::<Value>().await.unwrap());
    assert_task_space(server, agent, &finished).await;
    assert_eq!(finished["task_id"], task["task_id"]);
    finished
}

async fn replace(server: &Server, agent: &Value, task: &Value, changes: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        changes,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = done_result(response.json::<Value>().await.unwrap());
    assert_task_space(server, agent, &changed).await;
    assert_eq!(changed["task_id"], task["task_id"]);
    changed
}

async fn assert_unwritten(server: &Server, person: &Value, path: &str) {
    assert_eq!(
        list_page(server, person, path, &[("include_results", "true")]).await["results"]["items"],
        json!([])
    );
    let current = read(server, person, &task_key(1)).await;
    assert_eq!(current["result"], Value::Null);
    assert_eq!(current["result_version"], 0);
}

async fn check_history_queries(server: &Server, agent: &Value) {
    let task_id = read(server, agent, &task_key(1)).await["task_id"].clone();
    for query in [
        "include_results=true&include_outline=true",
        "include_results=true&cursor=invalid",
        "include_results=true&limit=0",
    ] {
        assert_problem(
            request(
                server,
                agent,
                Method::GET,
                &format!("{}/{}?{query}", tasks_path(), task_key(1)),
                Value::Null,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    for arguments in [
        json!({"include_results":true,"include_outline":true}),
        json!({"include_results":true,"cursor":"invalid"}),
        json!({"include_results":true,"limit":0}),
    ] {
        let mut arguments = arguments;
        arguments["task_id"] = task_id.clone();
        assert_eq!(
            call_error(server, agent, "get_task", arguments).await["code"],
            "validation.failed"
        );
    }
}

#[tokio::test]
async fn verify_task_web_api_flow() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Verify web API flow").await;
    let task_path = format!("{}/{}", tasks_path(), task_key(1));
    assert_verified_input_refusals(&server, &agent, &task_path).await;
    replace(
        &server,
        &agent,
        &task,
        json!({"result": {"headline": "All checks"}}),
    )
    .await;
    let finished = finish_with_four_verified_items(&server, &agent, &task).await;
    assert_eq!(finished["result"]["verified_count"], "0 of 4 checked");

    let bob = login(&server, "bob").await;
    let scout = authorize_for(&server, &bob, "Scout").await;
    space_member(&server, &person, Method::POST, "viewer").await;
    join_agent_in_space(&server, &bob, &scout, server.space_id(), "Scout").await;
    assert_viewer_verify_forbidden(&server, &bob, &scout, &task_path).await;

    space_member(&server, &person, Method::PATCH, "contributor").await;
    let same_party_agent = authorize_for(&server, &person, "Harbor peer").await;
    join_agent_in_space(
        &server,
        &person,
        &same_party_agent,
        server.space_id(),
        "Harbor peer",
    )
    .await;

    assert_independence_outcomes(&server, &person, &bob, &same_party_agent, &task_path).await;
    assert_verify_refusals(&server, &bob, &task_path).await;
    assert_failure_precedence_and_idempotency(&server, &bob, &scout, &same_party_agent, &task_path)
        .await;

    let history = list_page(&server, &person, &task_path, &[("include_results", "true")]).await;
    assert_eq!(
        history["results"]["items"][0]["result"]["verified_count"],
        "3 of 4 checked"
    );
    assert_eq!(
        read(&server, &person, &task_key(1)).await["result"]["verified"][0]["outcomes"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    server.stop().await;
}

async fn assert_verified_input_refusals(server: &Server, agent: &Value, task_path: &str) {
    let finish_path = format!("{task_path}/finish");
    let verify_path = format!("{task_path}/verified/V-1/verify");
    let before_done = request(
        server,
        agent,
        Method::POST,
        &verify_path,
        json!({"pass": true, "note": "Before done"}),
    )
    .await;
    assert_problem(before_done, StatusCode::NOT_FOUND, "not_found.generic").await;
    for (method, path, body) in [
        (
            Method::PATCH,
            task_path,
            json!({"result": {"headline": "Draft", "verified": [{"what": "Tests", "outcome": "pass"}]}}),
        ),
        (
            Method::POST,
            finish_path.as_str(),
            json!({"state": "failed", "reason": "Blocked", "result": {"verified": [{"what": "Tests", "outcome": "fail"}]}}),
        ),
    ] {
        let refused = assert_problem(
            request(server, agent, method, path, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(refused["errors"][0]["field"], "result.verified");
    }
    let long_body = json!({
        "state": "done",
        "result": {
            "headline": "Draft",
            "verified": [
                {"what": "a".repeat(11_000), "outcome": "pass"},
                {"what": "b".repeat(11_000), "outcome": "pass"}
            ]
        }
    });
    let resp = request(server, agent, Method::POST, &finish_path, long_body).await;
    let too_long =
        assert_problem(resp, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    assert_eq!(too_long["errors"][0]["field"], "result.verified");
    assert_eq!(too_long["errors"][0]["code"], "too_long");
    assert_eq!(
        too_long["errors"][0]["detail"],
        "T-1's Verified section is 22,000 characters; the limit is 20,000. Store the rest as a file."
    );
}

async fn finish_with_four_verified_items(server: &Server, agent: &Value, task: &Value) -> Value {
    let finished = finish_done(
        server,
        agent,
        task,
        json!({
            "state": "done",
            "result": {
                "verified": [
                    {"what": "CI build passes", "outcome": "pass", "evidence": "https://ci.example.com/runs/41"},
                    {"what": "Local command", "outcome": "not_run", "evidence": "cargo test --locked"},
                    {"what": "Manual review", "outcome": "fail"},
                    {"what": "Smoke suite", "outcome": "pass", "evidence": "https://ci.example.com/runs/42"}
                ]
            }
        }),
    )
    .await;
    assert_eq!(finished["result"]["headline"], "All checks");
    assert_eq!(finished["result"]["verified"][0]["key"], "V-1");
    assert_eq!(finished["result"]["verified"][0]["state"], "claimed_pass");
    assert_eq!(finished["result"]["verified"][1]["state"], "not_run");
    assert_eq!(finished["result"]["verified"][2]["state"], "failed");
    assert_eq!(
        finished["result"]["verified"][2]["state_line"],
        "failure reported by Research agent"
    );
    finished
}

async fn assert_viewer_verify_forbidden(
    server: &Server,
    bob: &Value,
    scout: &Value,
    task_path: &str,
) {
    for caller in [bob, scout] {
        assert_problem(
            request(
                server,
                caller,
                Method::POST,
                &format!("{task_path}/verified/V-1/verify"),
                json!({"pass": true, "note": "Viewer forbidden"}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
}

async fn assert_independence_outcomes(
    server: &Server,
    person: &Value,
    bob: &Value,
    same_party_agent: &Value,
    task_path: &str,
) {
    let v1 = post_verify(server, bob, task_path, "V-1", json!({"pass": true})).await;
    assert_eq!(v1["outcome"], "done");
    assert_eq!(v1["verified_count"], "1 of 4 checked");
    assert_eq!(v1["item"]["state"], "checked");
    assert_eq!(v1["item"]["state_line"], "bob checked this");
    assert_eq!(
        v1["item"]["outcomes"][0]["evidence"],
        "https://ci.example.com/runs/41"
    );
    assert_eq!(v1["item"]["outcomes"][0]["independent"], true);

    let v2 = post_verify(server, bob, task_path, "V-2", json!({"pass": true})).await;
    assert_eq!(v2["verified_count"], "2 of 4 checked");
    assert_eq!(v2["item"]["state"], "checked");
    assert_eq!(v2["item"]["outcomes"][0]["evidence"], Value::Null);

    let v3 = post_verify(
        server,
        person,
        task_path,
        "V-3",
        json!({"pass": true, "note": "Sponsor person verified"}),
    )
    .await;
    assert_eq!(v3["verified_count"], "3 of 4 checked");
    assert_eq!(v3["item"]["state"], "checked");
    assert_eq!(v3["item"]["outcomes"][0]["independent"], true);

    let v4 = post_verify(
        server,
        same_party_agent,
        task_path,
        "V-4",
        json!({"pass": true, "evidence": "https://ci.example.com/runs/43"}),
    )
    .await;
    assert_eq!(v4["verified_count"], "3 of 4 checked");
    assert_eq!(v4["item"]["state"], "claimed_pass");
    assert_eq!(v4["item"]["outcomes"][0]["independent"], false);
}

async fn assert_verify_refusals(server: &Server, bob: &Value, task_path: &str) {
    let stale = assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &format!("{task_path}/verified/V-1/verify"),
            json!({"pass": true, "version": 2}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.result_changed",
    )
    .await;
    assert_eq!(
        stale["detail"],
        "Nothing was recorded. T-1's result is at v1; the answer was for v2."
    );
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &format!("{task_path}/verified/V-99/verify"),
            json!({"pass": true}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn assert_failure_precedence_and_idempotency(
    server: &Server,
    bob: &Value,
    scout: &Value,
    same_party_agent: &Value,
    task_path: &str,
) {
    let failed = post_verify(
        server,
        scout,
        task_path,
        "V-1",
        json!({"pass": false, "evidence": "https://ci.example.com/runs/44"}),
    )
    .await;
    assert_eq!(failed["item"]["state"], "failed");
    assert_eq!(failed["item"]["state_line"], "failure reported by Scout");
    assert_eq!(failed["verified_count"], "2 of 4 checked");

    let same_party_pass = post_verify(
        server,
        same_party_agent,
        task_path,
        "V-1",
        json!({"pass": true, "note": "Retried"}),
    )
    .await;
    assert_eq!(same_party_pass["item"]["state"], "failed");

    let (replayed, _) = idempotency::replay(
        server,
        bob,
        (Method::POST, &format!("{task_path}/verified/V-1/verify")),
        (
            json!({"pass": true, "note": "Independent recheck"}),
            Some(json!({"pass": false, "note": "Mismatch"})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(replayed["item"]["state"], "checked");
    assert_eq!(replayed["verified_count"], "3 of 4 checked");
    assert_eq!(replayed["item"]["outcomes"].as_array().unwrap().len(), 4);
}

async fn post_verify(
    server: &Server,
    caller: &Value,
    task_path: &str,
    item: &str,
    body: Value,
) -> Value {
    let response = request(
        server,
        caller,
        Method::POST,
        &format!("{task_path}/verified/{item}/verify"),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()
}
