use crate::helpers::done_result;
use crate::idempotency;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    Server, TEST_PASSWORD, assert_problem, authorize_for, call, call_error, create_space,
    list_page, login, millis, namespace_path, namespace_space_path, request, task_key, with_millis,
};
use crate::space_members;

use super::helpers::{
    SPACE, append, assert_task_space, create, read, setup, space_member, tasks_path,
};

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "scenario covers draft replacement, promotion to done, provenance, and partial results"
)]
async fn change_task_keeps_draft_results_until_finish() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Versioned work").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    assert_unwritten(&server, &person, &path).await;
    let first = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"First headline","next":"First next"}}),
    )
    .await;
    assert_eq!(first["result_version"], 0);
    let second = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"next":"Next only"}}),
    )
    .await;
    assert_eq!(
        second["result"],
        json!({
            "headline":null,
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":"Next only",
            "confidence":null,
            "empty_sections":["headline","deliverables","decisions","verified","open","confidence"]
        })
    );
    assert_eq!(second["result_version"], 0);
    let third = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"Third headline","next":"Third next"}}),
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
        json!({
            "headline":"Third headline",
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":"Third next",
            "confidence":null,
            "empty_sections":["deliverables","decisions","verified","open","confidence"]
        })
    );
    let history = list_page(&server, &person, &path, &[("include_results", "true")]).await;
    assert_task_space(&server, &person, &history).await;
    assert_eq!(history["task_id"], task["task_id"]);
    assert_result_history(&history, &finished);
    assert_structured_provenance_and_deliverables(&server, &person, &agent).await;
    assert_failed_partial_result(&server, &person, &agent).await;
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
    let mut expected = winner.clone();
    expected.as_object_mut().unwrap().remove("say");
    assert_eq!(read(&server, &person, &task_key(1)).await, expected);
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
#[expect(
    clippy::too_many_lines,
    reason = "scenario verifies membership filtering and result history pagination"
)]
async fn read_task_results_checks_membership_and_history_queries() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Shared results").await;
    finish_done(
        &server,
        &agent,
        &task,
        json!({"state":"done","result":{"headline":"Shared","next":"Shared next"}}),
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
            json!({
                "headline":"Shared",
                "deliverables":[],
                "decisions":[],
                "verified":[],
                "open":[],
                "next":"Shared next",
                "confidence":null,
                "empty_sections":["deliverables","decisions","verified","open","confidence"]
            })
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
    let draft_verified = request(
        server,
        agent,
        Method::PATCH,
        task_path,
        json!({"result": {"headline": "Draft", "verified": [{"what": "Tests", "outcome": "pass"}]}}),
    )
    .await;
    assert_eq!(draft_verified.status(), StatusCode::OK);
    let draft_body: Value = draft_verified.json().await.unwrap();
    assert_eq!(draft_body["result_version"], 0);
    assert_eq!(draft_body["result"]["verified"][0]["state"], "claimed_pass");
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
                "headline": "All checks",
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

#[tokio::test]
async fn review_task_web_api_flow() {
    let (server, alice, _) = space_members::helpers::setup_with_space().await;
    let harbor = authorize_for(&server, &alice, "Harbor").await;
    join_agent_in_space(&server, &alice, &harbor, server.space_id(), "Harbor").await;
    for (username, role) in [
        ("bob", "admin"),
        ("carol", "contributor"),
        ("dave", "viewer"),
    ] {
        let add = request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/members", namespace_space_path("team")),
            json!({"person": username, "role": role}),
        )
        .await;
        assert_eq!(add.status(), StatusCode::CREATED);
    }
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let dave = login(&server, "dave").await;
    let scout = authorize_for(&server, &bob, "Scout").await;
    join_agent_in_space(&server, &bob, &scout, server.space_id(), "Scout").await;

    assert_unreviewed_direct_and_planned(&server, &alice, &harbor).await;
    assert_result_request_and_to_review_ordering(&server, (&alice, &bob, &carol), &harbor).await;
    assert_review_refusals(&server, (&alice, &bob, &dave), (&harbor, &scout)).await;
    assert_fallback_no_reviewer_and_withdraw(&server, (&alice, &bob, &carol), &harbor).await;
    let restarted =
        assert_review_task_ownerless_no_reviewer_replay(server, &alice, &dave, &harbor).await;
    restarted.stop().await;
}

async fn assert_unreviewed_direct_and_planned(server: &Server, alice: &Value, harbor: &Value) {
    let direct = create(server, harbor, SPACE, "Direct unreviewed").await;
    let planned =
        create_planned_child(server, harbor, &direct["task_id"], "Planned unreviewed").await;
    let done = finish_done(
        server,
        harbor,
        &direct,
        json!({"state": "done", "result": {"headline": "Direct done"}}),
    )
    .await;
    assert_eq!(done["review"], "unreviewed");
    assert_eq!(done["review_words"], "Delivered to alice");
    assert_eq!(
        done["say"],
        "T-1 is delivered to alice; no one outside alice's party will review it. Name a reviewer to ask for review."
    );
    let requests = list_page(server, alice, &namespace_path("/requests"), &[]).await;
    assert_eq!(requests["head"]["total"], 0);
    assert!(requests["items"].as_array().unwrap().is_empty());
    assert!(
        list_page(server, alice, &tasks_path(), &[("group", "done")]).await["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["key"] == "T-1")
    );

    let planned_done = finish_done(
        server,
        harbor,
        &planned,
        json!({"state": "done", "result": {"headline": "Planned done"}}),
    )
    .await;
    assert_eq!(planned_done["review"], "unreviewed");
    assert_eq!(planned_done["review_words"], "for Harbor");
    assert!(planned_done["say"].is_null());
}

async fn assert_result_request_and_to_review_ordering(
    server: &Server,
    (alice, bob, carol): (&Value, &Value, &Value),
    harbor: &Value,
) {
    let t3 = create(server, harbor, SPACE, "Review ask finish").await;
    let finished = finish_done(
        server,
        harbor,
        &t3,
        json!({"state": "done", "review": true, "result": {"headline": "Ready for review"}}),
    )
    .await;
    assert_eq!(finished["review"], "unreviewed");
    assert_eq!(finished["review_words"], "to review");
    assert_eq!(finished["review_request"]["kind"], "result");
    assert_eq!(finished["review_request"]["waits_on"]["name"], "bob");

    let t4 = create(server, harbor, SPACE, "Late review to carol").await;
    finish_done(
        server,
        harbor,
        &t4,
        json!({"state": "done", "result": {"headline": "Late done"}}),
    )
    .await;
    let asked = post_review(server, alice, &format!("{}/T-4", tasks_path()), "carol").await;
    assert_eq!(asked["review"], "unreviewed");
    assert_eq!(asked["review_words"], "to review");
    assert_eq!(asked["request"]["kind"], "result");
    assert_eq!(asked["request"]["waits_on"]["name"], "carol");

    let reqs = list_page(
        server,
        bob,
        &namespace_path("/requests"),
        &[("kind", "result")],
    )
    .await;
    assert_eq!(reqs["head"]["by_verb"]["review"], 1);
    let r1 = &reqs["items"][0];
    assert_eq!(r1["kind"], "result");
    assert_eq!(r1["verb"], "review");
    assert_eq!(r1["blocking"], false);
    assert_eq!(r1["target"]["kind"], "task");
    assert_eq!(r1["words"]["version"], 1);
    assert_eq!(r1["words"]["headline"], "Ready for review");

    let carol_also = list_page(server, carol, &namespace_path("/requests"), &[]).await;
    assert!(
        carol_also["also_decide"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == r1["id"])
    );
    assert_also_decide_excluded_and_to_review_order(server, (alice, carol), r1).await;
}

async fn assert_also_decide_excluded_and_to_review_order(
    server: &Server,
    (alice, carol): (&Value, &Value),
    r1: &Value,
) {
    let alice_also = list_page(server, alice, &namespace_path("/requests"), &[]).await;
    assert!(
        !alice_also["also_decide"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == r1["id"])
    );

    let carol_review = list_page(server, carol, &tasks_path(), &[("group", "to_review")]).await;
    let carol_keys: Vec<_> = carol_review["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["key"].as_str().unwrap())
        .collect();
    assert_eq!(carol_keys, ["T-4", "T-3"]);
    let alice_review = list_page(server, alice, &tasks_path(), &[("group", "to_review")]).await;
    let alice_keys: Vec<_> = alice_review["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["key"].as_str().unwrap())
        .collect();
    assert_eq!(alice_keys, ["T-3", "T-4"]);
    assert!(
        !list_page(server, alice, &tasks_path(), &[("group", "done")]).await["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["key"] == "T-3")
    );
}

async fn assert_review_refusals(
    server: &Server,
    (alice, bob, dave): (&Value, &Value, &Value),
    (harbor, scout): (&Value, &Value),
) {
    let duplicate = assert_problem(
        request(
            server,
            harbor,
            Method::POST,
            &format!("{}/T-3/review", tasks_path()),
            json!({"reviewer": "bob"}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.review_open",
    )
    .await;
    assert_eq!(
        duplicate["detail"],
        "T-3's result already waits on bob (R-1)."
    );

    let working = create(server, harbor, SPACE, "Still working").await;
    let working_review = format!(
        "{}/{}/review",
        tasks_path(),
        working["key"].as_str().unwrap()
    );
    assert_problem(
        request(
            server,
            harbor,
            Method::POST,
            &working_review,
            json!({"reviewer": "bob"}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;

    let t3_review = format!("{}/T-3/review", tasks_path());
    assert_review_caller_and_target_refusals(server, alice, (dave, bob, scout), &t3_review).await;
}

async fn assert_review_caller_and_target_refusals(
    server: &Server,
    alice: &Value,
    (dave, bob, scout): (&Value, &Value, &Value),
    t3_review: &str,
) {
    for caller in [dave, bob, scout] {
        assert_problem(
            request(
                server,
                caller,
                Method::POST,
                t3_review,
                json!({"reviewer": "bob"}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }

    let t1_review = format!("{}/T-1/review", tasks_path());
    for bad in ["dave", "unknown"] {
        let invalid = assert_problem(
            request(
                server,
                alice,
                Method::POST,
                &t1_review,
                json!({"reviewer": bad}),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(invalid["errors"][0]["field"], "reviewer");
    }
}

async fn assert_fallback_no_reviewer_and_withdraw(
    server: &Server,
    (alice, bob, _carol): (&Value, &Value, &Value),
    harbor: &Value,
) {
    let self_task = create(server, harbor, SPACE, "Own owner review").await;
    finish_done(
        server,
        harbor,
        &self_task,
        json!({"state": "done", "result": {"headline": "Self review done"}}),
    )
    .await;
    let self_asked = post_review(
        server,
        alice,
        &format!("{}/{}", tasks_path(), self_task["key"].as_str().unwrap()),
        "alice",
    )
    .await;
    assert_eq!(self_asked["request"]["waits_on"]["name"], "alice");

    let bob_space = create_space(server, bob, "Bob Space").await;
    let bob_slug = bob_space["slug"].as_str().unwrap();
    let bob_id = bob_space["id"].as_str().unwrap();
    let add = request(
        server,
        bob,
        Method::POST,
        &format!("{}/members", namespace_space_path(bob_slug)),
        json!({"person": "alice", "role": "contributor"}),
    )
    .await;
    assert_eq!(add.status(), StatusCode::CREATED);
    join_agent_in_space(server, alice, harbor, bob_id, "Harbor").await;
    let fallback_task = create(server, harbor, bob_slug, "Fallback ask").await;
    let bob_tasks = format!("{}/tasks", namespace_space_path(bob_slug));
    let bob_finished = request(
        server,
        harbor,
        Method::POST,
        &format!(
            "{}/{}/finish",
            bob_tasks,
            fallback_task["key"].as_str().unwrap()
        ),
        json!({"state": "done", "result": {"headline": "Fallback done"}}),
    )
    .await;
    assert_eq!(bob_finished.status(), StatusCode::OK);
    let fallback = post_review(
        server,
        harbor,
        &format!("{}/{}", bob_tasks, fallback_task["key"].as_str().unwrap()),
        "alice",
    )
    .await;
    assert_eq!(fallback["request"]["waits_on"]["name"], "bob");
    assert_solo_no_reviewer_and_idempotency(server, alice, harbor).await;
    assert_result_withdraw_refused(server, alice, harbor).await;
}

async fn assert_review_task_ownerless_no_reviewer_replay(
    server: Server,
    alice: &Value,
    dave: &Value,
    harbor: &Value,
) -> Server {
    let (dave_tasks, key) = setup_dave_ownerless_task(&server, alice, dave, harbor).await;
    let directory = server.stop().await;
    let users = [
        ("alice", TEST_PASSWORD),
        ("bob", TEST_PASSWORD),
        ("carol", TEST_PASSWORD),
    ];
    let restarted = Server::restart_with_users(directory, &users).await;
    let alice_re = login(&restarted, "alice").await;
    let (replayed, _) = idempotency::replay(
        &restarted,
        &alice_re,
        (Method::POST, &format!("{dave_tasks}/{key}/review")),
        (json!({"reviewer": "alice"}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(replayed["review"], "unreviewed");
    assert_eq!(replayed["review_words"], "No reviewer yet");
    assert_eq!(
        replayed["review_reason"],
        "No reviewer besides alice · ask an owner or admin of Dave Space"
    );
    assert!(replayed["request"].is_null());
    let readback = request(
        &restarted,
        &alice_re,
        Method::GET,
        &format!("{dave_tasks}/{key}"),
        Value::Null,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(readback["review_words"], "No reviewer yet");
    restarted
}

async fn setup_dave_ownerless_task(
    server: &Server,
    alice: &Value,
    dave: &Value,
    harbor: &Value,
) -> (String, String) {
    let dave_space = create_space(server, dave, "Dave Space").await;
    let dave_slug = dave_space["slug"].as_str().unwrap().to_owned();
    let dave_id = dave_space["id"].as_str().unwrap().to_owned();
    let add = request(
        server,
        dave,
        Method::POST,
        &format!("{}/members", namespace_space_path(&dave_slug)),
        json!({"person": "alice", "role": "contributor"}),
    )
    .await;
    assert_eq!(add.status(), StatusCode::CREATED);
    join_agent_in_space(server, alice, harbor, &dave_id, "Harbor").await;
    let ownerless = create(server, harbor, &dave_slug, "Ownerless review").await;
    let key = ownerless["key"].as_str().unwrap().to_owned();
    let dave_tasks = format!("{}/tasks", namespace_space_path(&dave_slug));
    let finished = request(
        server,
        harbor,
        Method::POST,
        &format!("{dave_tasks}/{key}/finish"),
        json!({"state": "done", "result": {"headline": "Ownerless done"}}),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);
    (dave_tasks, key)
}

async fn assert_solo_no_reviewer_and_idempotency(server: &Server, alice: &Value, harbor: &Value) {
    let solo = create_space(server, alice, "Solo").await;
    let solo_slug = solo["slug"].as_str().unwrap();
    let solo_id = solo["id"].as_str().unwrap();
    join_agent_in_space(server, alice, harbor, solo_id, "Harbor").await;
    let solo_task = create(server, harbor, solo_slug, "Solo task").await;
    let (replayed, _) = idempotency::replay(
        server,
        harbor,
        (
            Method::POST,
            &format!(
                "{}/tasks/{}/finish",
                namespace_space_path(solo_slug),
                solo_task["key"].as_str().unwrap()
            ),
        ),
        (
            json!({"state": "done", "review": true, "result": {"headline": "Solo done"}}),
            None,
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(replayed["review"], "unreviewed");
    assert_eq!(replayed["review_words"], "No reviewer yet");
    assert_eq!(
        replayed["review_reason"],
        "No reviewer besides alice · ask an owner or admin of Solo"
    );
    assert!(replayed["review_request"].is_null());
    let readback = request(
        server,
        alice,
        Method::GET,
        &format!(
            "{}/tasks/{}",
            namespace_space_path(solo_slug),
            solo_task["key"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(readback["review_words"], "No reviewer yet");
}

async fn assert_result_withdraw_refused(server: &Server, alice: &Value, harbor: &Value) {
    let t1_review = format!("{}/T-1/review", tasks_path());
    let (idem_review, _) = idempotency::replay(
        server,
        alice,
        (Method::POST, &t1_review),
        (
            json!({"reviewer": "bob"}),
            Some(json!({"reviewer": "carol"})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(idem_review["request"]["waits_on"]["name"], "bob");

    let req_id = read(server, alice, "T-3").await["review_request"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let withdraw = assert_problem(
        request(
            server,
            harbor,
            Method::POST,
            &format!("{}/{req_id}/withdraw", namespace_path("/requests")),
            json!({}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(withdraw["errors"][0]["field"], "request");
    assert_eq!(
        withdraw["errors"][0]["detail"],
        "Result requests cannot be withdrawn."
    );
}

async fn post_review(server: &Server, caller: &Value, task_path: &str, reviewer: &str) -> Value {
    let response = request(
        server,
        caller,
        Method::POST,
        &format!("{task_path}/review"),
        json!({"reviewer": reviewer}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()
}

async fn create_planned_child(
    server: &Server,
    harbor: &Value,
    parent: &Value,
    title: &str,
) -> Value {
    let response = request(
        server,
        harbor,
        Method::POST,
        &tasks_path(),
        json!({"title": title, "parent": parent}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let child = response.json::<Value>().await.unwrap();
    let claim = request(
        server,
        harbor,
        Method::POST,
        &format!("{}/{}/claim", tasks_path(), child["key"].as_str().unwrap()),
        json!({}),
    )
    .await;
    assert_eq!(claim.status(), StatusCode::OK);
    child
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

async fn link_deliverable(server: &Server, agent: &Value, task: &Value, address: &str) {
    let space_path = namespace_space_path(SPACE);
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{space_path}/tasks/{}/link",
            task["task_id"].as_str().unwrap()
        ),
        json!({"address": address, "summary": "Deliverable link"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn upload_deliverable(server: &Server, agent: &Value, task: &Value, role: &str, name: &str) {
    let space_path = namespace_space_path(SPACE);
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{space_path}/tasks/{}/upload",
            task["task_id"].as_str().unwrap()
        ),
        json!({
            "name": name,
            "size": 7,
            "role": role,
            "description": format!("{role} artifact"),
            "content": "content",
            "encoding": "utf-8"
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn assert_structured_provenance_and_deliverables(
    server: &Server,
    person: &Value,
    agent: &Value,
) {
    let task = create(server, agent, SPACE, "Structured provenance").await;
    let cp1 = append(server, agent, &task, "First checkpoint").await;
    let cp1_id = cp1["checkpoint"]["id"].as_str().unwrap().to_owned();
    link_deliverable(server, agent, &task, "https://example.com/one").await;
    upload_deliverable(server, agent, &task, "supporting", "support.txt").await;
    upload_deliverable(server, agent, &task, "requested", "report.txt").await;
    let first = replace(
        server,
        agent,
        &task,
        json!({"result": {
            "headline": "Initial structured",
            "decisions": [
                {"choice": "Use Postgres", "reason": "JSON + locks", "alternatives_ruled_out": "SQLite only", "dead_ends": "Tried XML"},
                {"choice": "Use Postgres", "reason": "JSON + locks"}
            ],
            "open": [{"kind": "watch_for", "text": "Cold start latency", "if_happens": "Warm pool"}]
        }}),
    )
    .await;
    assert_eq!(first["result"]["decisions"][0]["checkpoint"], cp1_id);
    assert_eq!(first["result"]["decisions"][1]["checkpoint"], cp1_id);
    assert_eq!(first["result"]["open"][0]["checkpoint"], cp1_id);

    let cp2 = append(server, agent, &task, "Second checkpoint").await;
    let cp2_id = cp2["checkpoint"]["id"].as_str().unwrap().to_owned();
    link_deliverable(server, agent, &task, "https://example.com/two").await;
    let second = replace(
        server,
        agent,
        &task,
        json!({"result": {
            "headline": "Refined structured",
            "decisions": [
                {"choice": "Use Postgres", "reason": "JSON + locks", "alternatives_ruled_out": "SQLite only", "dead_ends": "Tried XML"},
                {"choice": "Use Postgres", "reason": "JSON + locks"},
                {"choice": "Use Postgres", "reason": "JSON + locks"}
            ],
            "open": [
                {"kind": "note", "text": "Track pool size"},
                {"kind": "watch_for", "text": "Cold start latency", "if_happens": "Warm pool"}
            ],
            "next": "Run backfill",
            "confidence": {"level": "high", "reason": "Verified locally"}
        }}),
    )
    .await;
    assert_eq!(second["result"]["decisions"][0]["checkpoint"], cp1_id);
    assert_eq!(second["result"]["decisions"][1]["checkpoint"], cp1_id);
    assert_eq!(second["result"]["decisions"][2]["checkpoint"], cp2_id);
    assert_eq!(second["result"]["open"][0]["checkpoint"], cp2_id);
    assert_eq!(second["result"]["open"][1]["checkpoint"], cp1_id);
    assert_structured_finish_and_deliverables(server, person, agent, &task).await;
}

async fn assert_structured_finish_and_deliverables(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
) {
    let finished = finish_done(server, agent, task, json!({"state": "done"})).await;
    assert_eq!(finished["result_version"], 1);
    let keys: Vec<&str> = finished["result"]["deliverables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["F-3", "F-2", "F-1", "F-4"]);
    assert!(finished["result"]["deliverables"][0]["tombstone"].is_null());
    assert_eq!(
        finished["result"]["confidence"],
        json!({"level": "high", "reason": "Verified locally"})
    );
    assert_eq!(finished["result"]["empty_sections"], json!(["verified"]));
    let after_read = read(server, person, finished["key"].as_str().unwrap()).await;
    assert_eq!(after_read["result"], finished["result"]);
}

async fn assert_failed_partial_result(server: &Server, person: &Value, agent: &Value) {
    let task = create(server, agent, SPACE, "Failed partial work").await;
    let finish_path = format!(
        "{}/{}/finish",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let resp = request(
        server,
        agent,
        Method::POST,
        &finish_path,
        json!({
            "state": "failed",
            "reason": "Blocked",
            "result": {
                "verified": [{"what": "Partial check", "outcome": "fail"}],
                "open": [{"kind": "note", "text": "Need API key"}],
                "confidence": {"level": "low", "reason": "Only smoke checks ran"}
            }
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let failed: Value = resp.json().await.unwrap();
    assert_eq!(failed["result_version"], 0);
    assert_eq!(failed["result"]["headline"], Value::Null);
    assert_eq!(failed["result"]["verified"][0]["state"], "failed");
    assert_eq!(
        failed["result"]["confidence"],
        json!({"level": "low", "reason": "Only smoke checks ran"})
    );
    assert_eq!(
        failed["result"]["empty_sections"],
        json!(["headline", "deliverables", "decisions", "next"])
    );
    assert_eq!(
        read(server, person, failed["key"].as_str().unwrap()).await["result"],
        failed["result"]
    );
}
