use crate::comments::{add as add_comment, server_with_comments};
use crate::helpers::done_result;
use crate::idempotency;
use crate::inbox::{get_inbox, wait_for_inbox_update};
use chrono::{TimeDelta, Utc};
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
use super::{
    assert_outline_reset_after_write, outline_files, outline_has_object, outline_objects,
    read_settled_outline, wait_for_outline_changes,
};

const RESULT_UPDATES: &str = "/inbox?kind=results_and_tasks";

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "scenario covers draft replacement, promotion to done, provenance, and partial results"
)]
async fn change_task_keeps_draft_results_until_finish() {
    let (server, person) = server_with_comments().await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    let task = create(&server, &agent, SPACE, "Versioned work").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    assert_unwritten(&server, &person, &path).await;
    let comment_path = format!("{path}/comments");
    append(&server, &agent, &task, "Checked the reconciliation inputs").await;
    assert_checkpoint_has_no_thread(&server, &person, &comment_path).await;
    let outline = format!("{path}/outline");
    let before_drafts = read_settled_outline(&server, &person, &outline).await;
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
    // An earlier draft event can project the latest draft before the last write reaches the prefix.
    let checkpoint = append(&server, &agent, &task, "Ready for review").await;
    let working = list_page(&server, &person, &outline, &[]).await;
    let delta = wait_for_outline_changes(
        &server,
        &person,
        (&outline, before_drafts["revision"].as_str().unwrap()),
        "the checkpoint after draft replacement",
        |page| outline_has_object(page, &checkpoint["checkpoint"]["id"]),
    )
    .await;
    assert_eq!(delta["header"]["draft"], working["header"]["draft"]);
    assert!(delta["header"].get("files").is_none());
    assert_eq!(working["header"]["draft"], third["result"]);
    assert_eq!(working["objects"], json!([]));
    assert_result_version_malformed(&server, &agent, &task).await;
    let draft_comment = add_comment(
        &server,
        &person,
        &comment_path,
        json!({"body":"Review this draft."}),
    )
    .await;
    assert_eq!(draft_comment["version"]["number"], 0);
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
    let closed = list_page(&server, &person, &outline, &[]).await;
    let delta = wait_for_outline_changes(
        &server,
        &person,
        (&outline, delta["revision"].as_str().unwrap()),
        "the published result",
        |page| {
            outline_objects(page)
                .iter()
                .any(|row| row["kind"] == "result")
        },
    )
    .await;
    assert_eq!(delta["header"].get("draft"), Some(&Value::Null));
    assert_eq!(
        delta["chapters"].as_array().unwrap().last(),
        closed["chapters"].as_array().unwrap().last()
    );
    assert_eq!(delta["objects"], closed["objects"]);
    assert!(closed["header"]["draft"].is_null());
    let chapter = closed["chapters"].as_array().unwrap().last().unwrap();
    assert_eq!(chapter["state"], "closed");
    assert_eq!(chapter["closed_at"], closed["header"]["ended_at"]);
    assert_eq!(closed["objects"][0]["kind"], "result");
    assert_eq!(
        closed["objects"][0]["record"],
        history["results"]["items"][0]
    );
    let promoted = &list_page(&server, &person, &comment_path, &[]).await["items"][0];
    assert_eq!(promoted["version"]["id"], draft_comment["version"]["id"]);
    assert_eq!(promoted["version"]["number"], 1);
    assert_structured_provenance_and_deliverables(&server, &person, &agent).await;
    assert_failed_partial_result(&server, &person, &agent).await;
    assert_canceled_partial_comment(&server, &person, &agent).await;
    server.stop().await;
}

async fn assert_checkpoint_has_no_thread(server: &Server, person: &Value, path: &str) {
    assert_problem(
        request(
            server,
            person,
            Method::POST,
            path,
            json!({"body":"Review the checkpoint."}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "comment.not_offered",
    )
    .await;
    assert_eq!(list_page(server, person, path, &[]).await["count"], 0);
}

async fn assert_canceled_partial_comment(server: &Server, person: &Value, agent: &Value) {
    let task = create(server, agent, SPACE, "Canceled partial work").await;
    replace(
        server,
        agent,
        &task,
        json!({"result":{"headline":"Partial reconciliation"}}),
    )
    .await;
    let path = format!("{}/{}", tasks_path(), task["key"].as_str().unwrap());
    let canceled = request(
        server,
        agent,
        Method::POST,
        &format!("{path}/cancel"),
        json!({"reason":{"code":"stopped","words":"No further work required"}}),
    )
    .await;
    assert_eq!(canceled.status(), StatusCode::OK);
    let comment = add_comment(
        server,
        person,
        &format!("{path}/comments"),
        json!({"body":"Keep the partial findings."}),
    )
    .await;
    assert_eq!(comment["version"]["number"], 0);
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
            {
                "version": 1,
                "result": finished["result"],
                "person": "alice",
                "agent_name": "Research agent",
                "agent_id": finished["agent_id"],
                "created_at": millis(&finished["ended_at"]),
                "review": "unreviewed",
                "review_words": "Delivered to alice",
                "review_revision": 0,
                "verdicts": []
            }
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
    let checks = &history["results"]["items"][0]["result"]["verified"];
    let current = read(&server, &person, &task_key(1)).await;
    assert_eq!(
        current["result"]["verified"][0]["outcomes"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_outline_verification(&server, &person, &task_path, checks).await;
    server.stop().await;
}

async fn assert_outline_verification(
    server: &Server,
    person: &Value,
    task_path: &str,
    checks: &Value,
) {
    let outline = list_page(server, person, &format!("{task_path}/outline"), &[]).await;
    let objects = outline["objects"].as_array().unwrap();
    let verification = objects
        .iter()
        .find(|row| row["kind"] == "verification" && row["record"]["key"] == "V-1")
        .unwrap();
    assert_eq!(verification["result_version"], 1);
    assert_eq!(verification["record"]["evidence"], checks[0]["evidence"]);
    let closed = list_page(
        server,
        person,
        &format!("{task_path}/outline"),
        &[("chapter", "1")],
    )
    .await;
    assert_eq!(closed["chapters"][0]["state"], "closed");
    let closed_objects = closed["objects"].as_array().unwrap();
    assert!(closed_objects.contains(verification));
    assert!(
        closed_objects
            .iter()
            .all(|row| row["kind"] != "verification_outcome")
    );
    assert_eq!(verification["record"]["state"], "claimed_pass");
    assert_eq!(
        verification["record"]["state_line"],
        "Research agent says it passes"
    );
    assert_eq!(verification["record"]["outcomes"], json!([]));

    for outcome in checks[0]["outcomes"].as_array().unwrap() {
        let record = objects
            .iter()
            .find(|row| row["kind"] == "verification_outcome" && row["id"] == outcome["id"])
            .unwrap();
        assert_eq!(record["result_version"], 1);
        assert_eq!(record["item_key"], "V-1");
        assert_eq!(record["chapter"], 2);
        assert_eq!(record["record"], *outcome);
        assert_eq!(record["at"], outcome["at"]);
    }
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
    replace(
        server,
        agent,
        task,
        json!({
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
    append(server, agent, task, "Hand off the checks").await;
    let finished = finish_done(server, agent, task, json!({"state": "done"})).await;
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

async fn link_deliverable(
    server: &Server,
    agent: &Value,
    task: &Value,
    address: &str,
    reviewed_at: Option<&Value>,
) {
    let space_path = namespace_space_path(SPACE);
    let mut input = json!({"address": address, "summary": "Deliverable link"});
    if let Some(at) = reviewed_at {
        input["status"] = json!("Reviewed");
        input["status_at"] = at.clone();
    }
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{space_path}/tasks/{}/link",
            task["task_id"].as_str().unwrap()
        ),
        input,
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

const REVIEWED_LINK: &str = "https://example.com/one";

async fn assert_structured_provenance_and_deliverables(
    server: &Server,
    person: &Value,
    agent: &Value,
) {
    let task = create(server, agent, SPACE, "Structured provenance").await;
    let cp1 = append(server, agent, &task, "First checkpoint").await;
    let cp1_id = cp1["checkpoint"]["id"].as_str().unwrap().to_owned();
    let cp1_at = &cp1["checkpoint"]["at"];
    link_deliverable(server, agent, &task, REVIEWED_LINK, Some(cp1_at)).await;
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

    let cp2 = append_checkpoint_and_link(server, person, agent, &task).await;
    let cp2_id = cp2["checkpoint"]["id"].as_str().unwrap().to_owned();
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
    assert_dated_link(server, person, agent, &task, cp1_at).await;
    assert_structured_finish_and_deliverables(server, person, agent, &task).await;
}

async fn append_checkpoint_and_link(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
) -> Value {
    let path = format!("{}/{}/outline", tasks_path(), task["key"].as_str().unwrap());
    let before = read_settled_outline(server, person, &path).await;
    let future = json!((Utc::now() + TimeDelta::hours(1)).to_rfc3339());
    link_deliverable(
        server,
        agent,
        task,
        "https://example.com/two",
        Some(&future),
    )
    .await;
    let delta = wait_for_outline_changes(
        server,
        person,
        (&path, before["revision"].as_str().unwrap()),
        "the new deliverable link",
        |page| {
            outline_files([page])
                .values()
                .any(|row| row["record"]["link"]["address"] == "https://example.com/two")
        },
    )
    .await;
    let fresh = read_settled_outline(server, person, &path).await;
    assert_ne!(before["header"]["draft"], fresh["header"]["draft"]);
    assert_eq!(delta["header"]["draft"], fresh["header"]["draft"]);
    assert_eq!(outline_files([&before, &delta]), outline_files([&fresh]));

    let old = future_link_status(&fresh);
    let checkpoint = append(server, agent, task, "Second checkpoint").await;
    let delta = wait_for_outline_changes(
        server,
        person,
        (&path, fresh["revision"].as_str().unwrap()),
        "the second checkpoint",
        |page| outline_has_object(page, &checkpoint["checkpoint"]["id"]),
    )
    .await;
    let updated = list_page(server, person, &path, &[]).await;
    let moved = future_link_status(&delta);
    assert_eq!(old["id"], moved["id"]);
    assert_eq!(old["at"], moved["at"]);
    assert_eq!(old["chapter"].as_i64().unwrap() + 1, moved["chapter"]);
    assert_eq!(moved, future_link_status(&updated));
    assert_eq!(
        delta["chapters"],
        json!(&updated["chapters"].as_array().unwrap()[1..])
    );
    checkpoint
}

fn future_link_status(outline: &Value) -> &Value {
    outline_objects(outline)
        .iter()
        .find(|row| {
            row["kind"] == "link_status"
                && row["record"]["link"]["address"] == "https://example.com/two"
        })
        .unwrap()
}

async fn assert_dated_link(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    at: &Value,
) {
    let path = format!("{}/{}", tasks_path(), task["key"].as_str().unwrap());
    let outline = read_settled_outline(server, person, &format!("{path}/outline")).await;
    let objects = outline_objects(&outline);
    let statuses = objects
        .iter()
        .filter(|row| {
            row["kind"] == "link_status" && row["record"]["link"]["address"] == REVIEWED_LINK
        })
        .collect::<Vec<_>>();
    assert_eq!(statuses.len(), 1);
    let status = statuses[0];
    assert_eq!(status["record"]["link"]["status"], "Reviewed");
    assert_eq!(status["at"], *at);
    assert_eq!(status["chapter"], 1);
    let linked = objects
        .iter()
        .find(|row| row["kind"] == "file" && row["id"] == status["id"])
        .unwrap();
    assert_eq!(linked["at"], linked["record"]["created_at"]);
    assert_eq!(linked["record"]["link"]["address"], REVIEWED_LINK);
    assert!(linked["record"]["link"]["status"].is_null());
    assert_cleared_link_status(server, (person, agent), &path, &outline, at).await;
}

async fn assert_cleared_link_status(
    server: &Server,
    (person, agent): (&Value, &Value),
    path: &str,
    before: &Value,
    at: &Value,
) {
    let cleared = request(
        server,
        agent,
        Method::POST,
        &format!("{path}/link"),
        json!({"address":REVIEWED_LINK}),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::OK);
    let outline = format!("{path}/outline");
    assert_outline_reset_after_write(
        server,
        person,
        &outline,
        before["revision"].as_str().unwrap(),
    )
    .await;
    let timestamp_only = request(
        server,
        agent,
        Method::POST,
        &format!("{path}/link"),
        json!({"address":"https://example.com/two", "status_at":at}),
    )
    .await;
    assert_eq!(timestamp_only.status(), StatusCode::OK);
    let fresh = list_page(server, person, &outline, &[]).await;
    assert!(
        fresh["objects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] != "link_status")
    );
    let count = |outline: &Value| outline["chapters"][0]["count"].as_u64().unwrap();
    assert_eq!(count(&fresh) + 1, count(before));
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

#[tokio::test]
async fn task_verdicts_and_next_attempt_web_api_flow() {
    let (server, alice) = server_with_comments().await;
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let dave = login(&server, "dave").await;
    for (user, role) in [
        ("bob", "contributor"),
        ("carol", "admin"),
        ("dave", "viewer"),
    ] {
        let added = request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/members", namespace_space_path(SPACE)),
            json!({"person": user, "role": role}),
        )
        .await;
        assert_eq!(added.status(), StatusCode::CREATED);
    }
    let alice_agent = authorize_for(&server, &alice, "Alice agent").await;
    let alice_agent_2 = authorize_for(&server, &alice, "Alice peer").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    join_agent_in_space(
        &server,
        &alice,
        &alice_agent,
        server.space_id(),
        "Alice agent",
    )
    .await;
    join_agent_in_space(
        &server,
        &alice,
        &alice_agent_2,
        server.space_id(),
        "Alice peer",
    )
    .await;
    join_agent_in_space(&server, &bob, &bob_agent, server.space_id(), "Bob agent").await;

    assert_verdict_role_and_party_matrix(
        &server,
        (&alice, &bob, &carol, &dave),
        (&alice_agent, &bob_agent),
    )
    .await;
    assert_verdict_validation_and_state_refusals(&server, &alice, &alice_agent).await;
    assert_concurrent_race_and_supersede(&server, (&alice, &carol), &alice_agent).await;
    assert_next_attempt_claim_and_v2_isolation(
        &server,
        (&alice, &bob, &carol),
        (&alice_agent, &alice_agent_2, &bob_agent),
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn task_verdicts_tell_sponsor_of_each_recorded_verdict() {
    let (server, alice, agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &alice, Method::POST, "admin").await;

    record_sponsored_verdicts(&server, (&alice, &bob), &agent).await;

    let declined = assert_sponsor_updates(&server, &alice).await;
    let others = get_inbox(
        &server,
        bob["access_token"].as_str().unwrap(),
        &namespace_path(RESULT_UPDATES),
    )
    .await
    .unwrap();
    assert_eq!(others["items"], json!([]));
    assert_declined_task_update(&server, &alice, &declined).await;
    server.stop().await;
}

async fn record_sponsored_verdicts(server: &Server, (alice, bob): (&Value, &Value), agent: &Value) {
    finish_for_verdict(server, agent, "First work", false, None).await;
    post_verdict_ok(server, bob, "T-1", "accept", json!({"version": 1})).await;
    let returned = json!({"version": 1, "reason": "Add a citation", "review_revision": 1});
    post_verdict_ok(server, bob, "T-1", "return", returned).await;

    let claim_path = format!("{}/T-1/claim", tasks_path());
    let claimed = request(server, agent, Method::POST, &claim_path, json!({})).await;
    assert_eq!(claimed.status(), StatusCode::OK);
    let claimed = claimed.json::<Value>().await.unwrap();
    let cited = json!({"state": "done", "result": {"headline": "First work, cited"}});
    finish_done(server, agent, &claimed, cited).await;
    let stale_path = format!("{}/T-1/accept", tasks_path());
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &stale_path,
            json!({"version": 1}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.version_changed",
    )
    .await;
    post_verdict_ok(server, alice, "T-1", "accept", json!({"version": 2})).await;

    finish_for_verdict(server, agent, "Second work", false, None).await;
    let declined = json!({"version": 1, "reason": "not_needed"});
    post_verdict_ok(server, bob, "T-2", "decline", declined).await;
}

async fn assert_sponsor_updates(server: &Server, alice: &Value) -> String {
    let token = alice["access_token"].as_str().unwrap();
    let decline = "bob declined T-2's result v1 · Team";
    let inbox = wait_for_inbox_update(server, token, &namespace_path(RESULT_UPDATES), |item| {
        item["text"] == decline
    })
    .await
    .unwrap();
    let items = inbox["items"].as_array().unwrap();
    for item in items {
        assert_eq!(
            json!([item["kind"], item["space"]["name"], item["agent"]["name"]]),
            json!(["result", "Team", "Research agent"])
        );
    }
    let lines: Vec<_> = items
        .iter()
        .map(|item| json!([item["text"], item["record_key"]]))
        .collect();
    let delivered = |key: &str| {
        json!([
            format!("Research agent delivered a result on {key} · Team"),
            key
        ])
    };
    assert_eq!(
        json!(lines),
        json!([
            [decline, "T-2"],
            delivered("T-2"),
            [
                "alice accepted T-1's result v2 · alice's own agent's work · Team",
                "T-1"
            ],
            delivered("T-1"),
            ["bob requested changes on T-1's result v1 · Team", "T-1"],
            ["bob accepted T-1's result v1 · Team", "T-1"],
            delivered("T-1"),
        ])
    );
    items[0]["id"].as_str().unwrap().to_owned()
}

async fn assert_declined_task_update(server: &Server, alice: &Value, id: &str) {
    let token = alice["access_token"].as_str().unwrap();
    let shown = get_inbox(server, token, &namespace_path(&format!("/inbox/{id}")))
        .await
        .unwrap();
    let record = &shown["records"][0];
    assert_eq!(
        json!([
            record["key"],
            record["state"],
            record["read_command"],
            shown["not_me"]
        ]),
        json!([
            "T-2",
            "Done",
            "lorebay task show T-2 --space team/team",
            null
        ])
    );
}

async fn finish_for_verdict(
    server: &Server,
    agent: &Value,
    title: &str,
    review: bool,
    verified: Option<Value>,
) -> Value {
    let task = create(server, agent, SPACE, title).await;
    let id = task["task_id"].as_str().unwrap();
    let mut result = json!({"headline": format!("{title} done")});
    if let Some(items) = verified {
        result["verified"] = items;
    }
    let mut body = json!({"state": "done", "result": result});
    if review {
        body["review"] = json!(true);
    }
    let resp = request(
        server,
        agent,
        Method::POST,
        &format!("{}/{id}/finish", tasks_path()),
        body,
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json::<Value>().await.unwrap()
}

async fn assert_verdict_role_and_party_matrix(
    server: &Server,
    (alice, bob, _carol, dave): (&Value, &Value, &Value, &Value),
    (alice_agent, bob_agent): (&Value, &Value),
) {
    let bob_path = assert_contributor_decisions_and_refusals(server, (bob, dave), bob_agent).await;
    assert_party_accept_and_return_words(server, (alice, bob), alice_agent, &bob_path).await;
}

async fn assert_contributor_decisions_and_refusals(
    server: &Server,
    (bob, dave): (&Value, &Value),
    bob_agent: &Value,
) -> String {
    let t_bob = finish_for_verdict(server, bob_agent, "Bob party work", true, None).await;
    let bob_path = format!("{}/{}", tasks_path(), t_bob["key"].as_str().unwrap());
    let req_id = t_bob["review_request"]["id"].as_str().unwrap();
    let bob_req = request(
        server,
        bob,
        Method::GET,
        &format!("{}/{req_id}", namespace_path("/requests")),
        Value::Null,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let bob_decisions: Vec<_> = bob_req["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["operation"].as_str())
        .collect();
    assert!(!bob_decisions.contains(&"accept_task"));
    assert!(bob_decisions.contains(&"return_task"));
    assert!(bob_decisions.contains(&"decline_task"));
    assert_eq!(bob_req["decisions"][0]["bound"]["version"], 1);
    assert!(bob_req["decisions"][0]["bound"]["task"].is_string());
    for (verb, payload) in [
        ("accept", json!({"version": 1})),
        ("return", json!({"version": 1, "reason": "Viewer cannot"})),
        ("decline", json!({"version": 1, "reason": "not_needed"})),
    ] {
        assert_problem(
            request(
                server,
                dave,
                Method::POST,
                &format!("{bob_path}/{verb}"),
                payload.clone(),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        assert_problem(
            request(
                server,
                bob_agent,
                Method::POST,
                &format!("{bob_path}/{verb}"),
                payload,
            )
            .await,
            StatusCode::FORBIDDEN,
            "caller.person_only",
        )
        .await;
    }
    bob_path
}

async fn post_verdict_ok(
    server: &Server,
    caller: &Value,
    key: &str,
    verb: &str,
    body: Value,
) -> Value {
    let response = request(
        server,
        caller,
        Method::POST,
        &format!("{}/{key}/{verb}", tasks_path()),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()
}

async fn assert_party_accept_and_return_words(
    server: &Server,
    (alice, bob): (&Value, &Value),
    alice_agent: &Value,
    bob_path: &str,
) {
    assert_own_party_accept_denied_and_return(server, bob, bob_path).await;
    assert_owner_own_accept_and_other_party_accept(server, (alice, bob), alice_agent).await;
}

async fn assert_own_party_accept_denied_and_return(server: &Server, bob: &Value, bob_path: &str) {
    let own_denied = assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &format!("{bob_path}/accept"),
            json!({"version": 1}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert!(
        own_denied["detail"]
            .as_str()
            .unwrap()
            .contains("own agent made it")
    );
    let returned = request(
        server,
        bob,
        Method::POST,
        &format!("{bob_path}/return"),
        json!({"version": 1, "reason": "Own party return", "tag": "incomplete"}),
    )
    .await;
    assert_eq!(returned.status(), StatusCode::OK);
    assert_eq!(
        returned.json::<Value>().await.unwrap()["review"],
        "changes_requested"
    );
}

async fn assert_owner_own_accept_and_other_party_accept(
    server: &Server,
    (alice, bob): (&Value, &Value),
    alice_agent: &Value,
) {
    let t_own_accept =
        finish_for_verdict(server, alice_agent, "Alice own accept", false, None).await;
    let own_key = t_own_accept["key"].as_str().unwrap();
    let own_json = post_verdict_ok(server, alice, own_key, "accept", json!({"version": 1})).await;
    assert_eq!(own_json["review_words"], "accepted");
    assert_eq!(own_json["verdict"]["own_party"], true);
    assert_eq!(
        own_json["verdict"]["words"],
        "accepted v1 by alice · alice's own agent's work"
    );
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{}/{own_key}/review", tasks_path()),
            json!({"reviewer": "carol"}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;

    let t_alice =
        finish_for_verdict(server, alice_agent, "Bob accepts Alice work", false, None).await;
    let bob_acc = post_verdict_ok(
        server,
        bob,
        t_alice["key"].as_str().unwrap(),
        "accept",
        json!({"version": 1}),
    )
    .await;
    assert_eq!(bob_acc["verdict"]["own_party"], false);
    assert_eq!(bob_acc["verdict"]["words"], "accepted v1 by bob");
}

async fn assert_verdict_validation_and_state_refusals(
    server: &Server,
    alice: &Value,
    alice_agent: &Value,
) {
    let working = create(server, alice_agent, SPACE, "Still working").await;
    let working_path = format!("{}/{}", tasks_path(), working["key"].as_str().unwrap());
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{working_path}/accept"),
            json!({"version": 1}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;

    let done = finish_for_verdict(server, alice_agent, "Validation target", false, None).await;
    assert_done_validation_and_wrong_approach(
        server,
        alice,
        done["key"].as_str().unwrap(),
        working["key"].as_str().unwrap(),
    )
    .await;
}

async fn assert_done_validation_and_wrong_approach(
    server: &Server,
    alice: &Value,
    done_key: &str,
    working_key: &str,
) {
    let done_path = format!("{}/{done_key}", tasks_path());
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{done_path}/return"),
            json!({"version": 1}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    for bad in [
        json!({"version": 1, "reason": "duplicate"}),
        json!({"version": 1, "reason": "duplicate", "of": done_key}),
        json!({"version": 1, "reason": "not_needed", "of": working_key}),
        json!({"version": 0}),
    ] {
        let verb = if bad.get("reason").is_some() {
            "decline"
        } else {
            "accept"
        };
        assert_problem(
            request(
                server,
                alice,
                Method::POST,
                &format!("{done_path}/{verb}"),
                bad,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let wrong_approach = post_verdict_ok(
        server,
        alice,
        done_key,
        "decline",
        json!({"version": 1, "reason": "wrong_approach"}),
    )
    .await;
    assert_eq!(wrong_approach["review_words"], "declined");
    assert_eq!(
        wrong_approach["verdict"]["words"],
        "declined: wrong approach"
    );
}

async fn assert_concurrent_race_and_supersede(
    server: &Server,
    (alice, carol): (&Value, &Value),
    alice_agent: &Value,
) {
    let t_dup = finish_for_verdict(server, alice_agent, "Duplicate reference", false, None).await;
    let raced = finish_for_verdict(server, alice_agent, "Raced review", true, None).await;
    let key = raced["key"].as_str().unwrap();
    assert_concurrent_accept_race(server, (alice, carol), &raced, key).await;
    assert_supersede_chain_and_declined_refusal(
        server,
        (alice, carol),
        alice_agent,
        key,
        t_dup["key"].as_str().unwrap(),
    )
    .await;
}

async fn assert_concurrent_accept_race(
    server: &Server,
    (alice, carol): (&Value, &Value),
    raced: &Value,
    key: &str,
) {
    let req_id = raced["review_request"]["id"].as_str().unwrap();
    let req_key = raced["review_request"]["key"].as_str().unwrap();
    let accept_path = format!("{}/{key}/accept", tasks_path());
    let (r1, r2) = tokio::join!(
        request(
            server,
            alice,
            Method::POST,
            &accept_path,
            json!({"version": 1})
        ),
        request(
            server,
            carol,
            Method::POST,
            &accept_path,
            json!({"version": 1})
        )
    );
    let statuses = [r1.status(), r2.status()];
    assert!(statuses.contains(&StatusCode::OK));
    assert!(statuses.contains(&StatusCode::CONFLICT));
    let (winner, loser) = if r1.status() == StatusCode::CONFLICT {
        ("carol", r1)
    } else {
        ("alice", r2)
    };
    let loser_body = loser.json::<Value>().await.unwrap();
    assert_eq!(loser_body["code"], "request.already_decided");
    assert!(loser_body["detail"].as_str().unwrap().contains(req_key));
    assert!(
        loser_body["detail"]
            .as_str()
            .unwrap()
            .contains(&format!("already accepted by {winner}"))
    );
    assert_eq!(
        read(server, alice, key).await["verdicts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_resolved_accept_request(server, alice, req_id).await;
}

async fn assert_resolved_accept_request(server: &Server, alice: &Value, req_id: &str) {
    let req_read = request(
        server,
        alice,
        Method::GET,
        &format!("{}/{req_id}", namespace_path("/requests")),
        Value::Null,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(req_read["status"], "resolved");
    assert_eq!(req_read["resolution"]["decision"], "accept_task");
    assert!(
        req_read["resolution"]["outcome"]
            .as_str()
            .unwrap()
            .contains("accepted v1")
    );
}

async fn assert_supersede_chain_and_declined_refusal(
    server: &Server,
    (alice, carol): (&Value, &Value),
    alice_agent: &Value,
    key: &str,
    dup_key: &str,
) {
    let return_body = json!({"version": 1, "reason": "Need second pass", "tag": "needs_evidence", "review_revision": 1});
    let (replayed, _) = idempotency::replay(
        server,
        alice,
        (Method::POST, &format!("{}/{key}/return", tasks_path())),
        (return_body.clone(), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(replayed["review_words"], "returned");
    assert_eq!(replayed["review_revision"], 2);
    assert_repeat_return_rules(server, (alice, carol), key, &return_body).await;
    assert_decline_and_final_refusals(server, alice, alice_agent, key, dup_key).await;
}

async fn assert_repeat_return_rules(
    server: &Server,
    (alice, carol): (&Value, &Value),
    key: &str,
    return_body: &Value,
) {
    for rev in [1_i64, 2] {
        let mut body = return_body.clone();
        body["review_revision"] = json!(rev);
        let repeat = post_verdict_ok(server, alice, key, "return", body).await;
        assert_eq!(repeat["review_revision"], 2);
        assert_eq!(
            read(server, alice, key).await["verdicts"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    assert_problem(
        request(
            server,
            carol,
            Method::POST,
            &format!("{}/{key}/return", tasks_path()),
            json!({"version": 1, "reason": "Need second pass", "tag": "needs_evidence", "review_revision": 2}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
}

async fn assert_decline_and_final_refusals(
    server: &Server,
    alice: &Value,
    alice_agent: &Value,
    key: &str,
    dup_key: &str,
) {
    let declined = post_verdict_ok(
        server,
        alice,
        key,
        "decline",
        json!({"version": 1, "reason": "duplicate", "of": dup_key, "review_revision": 2}),
    )
    .await;
    assert_eq!(declined["review_words"], "declined");
    assert_eq!(
        declined["verdict"]["words"],
        format!("declined: duplicate of {dup_key}")
    );
    assert_eq!(
        read(server, alice, key).await["verdicts"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{}/{key}/accept", tasks_path()),
            json!({"version": 1, "review_revision": 3}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
    assert_problem(
        request(
            server,
            alice_agent,
            Method::POST,
            &format!("{}/{key}/review", tasks_path()),
            json!({"reviewer": "carol"}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
}

async fn assert_next_attempt_claim_and_v2_isolation(
    server: &Server,
    (alice, _bob, carol): (&Value, &Value, &Value),
    (alice_agent, alice_agent_2, bob_agent): (&Value, &Value, &Value),
) {
    let (task_path, cp1_id) = assert_returned_group_and_other_sponsor_refusal(
        server,
        (alice, carol),
        (alice_agent, bob_agent),
    )
    .await;
    assert_attempt_two_claim_and_v2_isolation(
        server,
        (alice, carol),
        alice_agent_2,
        (&task_path, &cp1_id),
    )
    .await;
}

async fn finish_attempt_one_structured(server: &Server, alice_agent: &Value) -> (Value, String) {
    let task = create(server, alice_agent, SPACE, "Next attempt work").await;
    let cp1 = append(server, alice_agent, &task, "Attempt 1 checkpoint").await;
    let cp1_id = cp1["checkpoint"]["id"].as_str().unwrap().to_owned();
    upload_deliverable(server, alice_agent, &task, "requested", "v1-report.txt").await;
    let finished = finish_done(
        server,
        alice_agent,
        &task,
        json!({
            "state": "done",
            "review": true,
            "result": {
                "headline": "Attempt 1 done",
                "decisions": [{"choice": "Start with v1", "reason": "Baseline", "alternatives_ruled_out": "Skip draft", "dead_ends": "Old script"}],
                "verified": [{"what": "V1 check", "outcome": "pass", "evidence": "https://ci.example.com/v1"}],
                "open": [
                    {"kind": "note", "text": "Review v1 report"},
                    {"kind": "watch_for", "text": "Memory growth", "if_happens": "Profile heap"}
                ],
                "next": "Add second citation if returned",
                "confidence": {"level": "medium", "reason": "Single pass only"}
            }
        }),
    )
    .await;
    (finished, cp1_id)
}

async fn assert_returned_group_and_other_sponsor_refusal(
    server: &Server,
    (alice, carol): (&Value, &Value),
    (alice_agent, bob_agent): (&Value, &Value),
) -> (String, String) {
    let (task, cp1_id) = finish_attempt_one_structured(server, alice_agent).await;
    let key = task["key"].as_str().unwrap();
    let task_path = format!("{}/{key}", tasks_path());
    let pass_v1 = json!({"pass": true, "evidence": "https://ci.example.com/carol-v1"});
    post_verify(server, carol, &task_path, "V-1", pass_v1).await;
    assert_eq!(read(server, alice, key).await["group"], "to_review");
    assert_returned_group_ordering(server, (alice, carol, bob_agent), key).await;
    let claim = request(
        server,
        bob_agent,
        Method::POST,
        &format!("{task_path}/claim"),
        json!({}),
    )
    .await;
    let other_sponsor = assert_problem(claim, StatusCode::FORBIDDEN, "task.other_sponsor").await;
    assert!(
        other_sponsor["detail"]
            .as_str()
            .unwrap()
            .contains("Only alice's agents may take")
    );
    assert_returned_claim_finish_review_v2(server, bob_agent).await;
    (task_path, cp1_id)
}

async fn assert_returned_claim_finish_review_v2(server: &Server, bob_agent: &Value) {
    let claimed = request(
        server,
        bob_agent,
        Method::POST,
        &format!("{}/T-1/claim", tasks_path()),
        json!({}),
    )
    .await;
    assert_eq!(claimed.status(), StatusCode::OK);
    let claimed_json = claimed.json::<Value>().await.unwrap();
    assert_eq!(claimed_json["attempt"], 2);
    let finished_v2 = finish_done(
        server,
        bob_agent,
        &claimed_json,
        json!({"state": "done", "review": true, "result": {"headline": "T-1 attempt 2"}}),
    )
    .await;
    assert_eq!(finished_v2["result_version"], 2);
    assert_eq!(finished_v2["review_words"], "v2 to review");
    assert_eq!(finished_v2["group"], "to_review");
}

async fn assert_returned_group_ordering(
    server: &Server,
    (alice, carol, bob_agent): (&Value, &Value, &Value),
    alice_key: &str,
) {
    let bob_ret = finish_for_verdict(server, bob_agent, "Bob returned first", false, None).await;
    let bob_key = bob_ret["key"].as_str().unwrap();
    let bob_return = json!({"version": 1, "reason": "Bob fix"});
    post_verdict_ok(server, carol, bob_key, "return", bob_return).await;
    let alice_return =
        json!({"version": 1, "reason": "Add second citation", "tag": "needs_evidence"});
    post_verdict_ok(server, carol, alice_key, "return", alice_return).await;
    let mut keys = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut params = vec![("group", "returned"), ("limit", "1")];
        if let Some(next) = cursor.as_deref() {
            params.push(("cursor", next));
        }
        let page = list_page(server, alice, &tasks_path(), &params).await;
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        if keys.is_empty() {
            assert_eq!(items[0]["review_reason"], "Add second citation");
        }
        keys.push(items[0]["key"].as_str().unwrap().to_owned());
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(keys, [alice_key, "T-1", bob_key]);

    assert_problem(
        request(
            server,
            bob_agent,
            Method::POST,
            &format!("{}/{bob_key}/review", tasks_path()),
            json!({"reviewer": "carol"}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
    let superseded = post_verdict_ok(
        server,
        carol,
        bob_key,
        "accept",
        json!({"version": 1, "review_revision": 1}),
    )
    .await;
    assert_eq!(superseded["review_words"], "accepted");
    let after_supersede = list_page(server, alice, &tasks_path(), &[("group", "returned")]).await;
    assert!(
        !after_supersede["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["key"] == bob_key)
    );
}

async fn assert_attempt_two_claim_and_v2_isolation(
    server: &Server,
    (alice, carol): (&Value, &Value),
    alice_agent_2: &Value,
    (task_path, cp1_id): (&str, &str),
) {
    let claimed = request(
        server,
        alice_agent_2,
        Method::POST,
        &format!("{task_path}/claim"),
        json!({}),
    )
    .await;
    assert_eq!(claimed.status(), StatusCode::OK);
    let claimed_json = claimed.json::<Value>().await.unwrap();
    assert_eq!(claimed_json["state"], "working");
    assert_eq!(claimed_json["attempt"], 2);
    assert_eq!(claimed_json["result"], Value::Null);
    assert_eq!(claimed_json["return_reason"], "Add second citation");
    assert_eq!(claimed_json["return_tag"], "needs_evidence");

    let comment = add_comment(
        server,
        alice,
        &format!("{task_path}/comments"),
        json!({"body":"The first result needs a citation."}),
    )
    .await;
    assert_eq!(comment["version"]["number"], 1);
    assert_eq!(comment["version"]["is_latest"], true);

    let cp2 = append(server, alice_agent_2, &claimed_json, "Attempt 2 checkpoint").await;
    let cp2_id = cp2["checkpoint"]["id"].as_str().unwrap().to_owned();
    link_deliverable(
        server,
        alice_agent_2,
        &claimed_json,
        "https://example.com/v2-citation",
        None,
    )
    .await;
    let finished_v2 = finish_done(
        server,
        alice_agent_2,
        &claimed_json,
        json!({
            "state": "done",
            "result": {
                "headline": "Attempt 2 complete",
                "decisions": [{"choice": "Keep v1 core and add v2 citation", "reason": "Addresses return"}],
                "verified": [{"what": "V2 check", "outcome": "pass", "evidence": "https://ci.example.com/v2"}],
                "open": [{"kind": "note", "text": "Ready for re-review"}],
                "next": "Merge after approval",
                "confidence": {"level": "high", "reason": "All citations added"}
            }
        }),
    )
    .await;
    assert_eq!(finished_v2["result_version"], 2);
    assert_eq!(finished_v2["attempt"], 2);
    assert_two_attempt_structured_sections(server, alice, task_path, (cp1_id, &cp2_id)).await;
    assert_v2_review_and_stale_v1_verdict(server, (alice, carol), task_path).await;
}

async fn assert_v2_review_and_stale_v1_verdict(
    server: &Server,
    (alice, carol): (&Value, &Value),
    task_path: &str,
) {
    let review_key = uuid::Uuid::now_v7().to_string();
    let review_path = format!("{task_path}/review");
    let first_review = idempotency::send(
        server,
        alice,
        (Method::POST, &review_path, &review_key),
        json!({"reviewer": "carol"}),
    )
    .await;
    assert_eq!(first_review.status(), StatusCode::OK);
    let first_review_json = first_review.json::<Value>().await.unwrap();
    assert_eq!(first_review_json["review_words"], "v2 to review");
    let replay_review = idempotency::send(
        server,
        alice,
        (Method::POST, &review_path, &review_key),
        json!({"reviewer": "carol"}),
    )
    .await;
    assert_eq!(replay_review.status(), StatusCode::OK);
    assert_eq!(
        replay_review.json::<Value>().await.unwrap()["review_words"],
        "v2 to review"
    );
    let stale_ver = assert_problem(
        request(
            server,
            carol,
            Method::POST,
            &format!("{task_path}/accept"),
            json!({"version": 1}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.version_changed",
    )
    .await;
    assert!(
        stale_ver["detail"]
            .as_str()
            .unwrap()
            .contains("result is at v2; the answer was for v1")
    );
}

async fn assert_outline_attempts(server: &Server, viewer: &Value, path: &str, verdict: &Value) {
    let outline = list_page(server, viewer, &format!("{path}/outline"), &[]).await;
    let objects = outline["objects"].as_array().unwrap();
    let versions = objects
        .iter()
        .filter(|row| row["kind"] == "result")
        .map(|row| &row["record"]["version"])
        .collect::<Vec<_>>();
    assert_eq!(versions, [&json!(1), &json!(2)]);
    let standing = objects
        .iter()
        .find(|row| row["id"] == verdict["id"])
        .unwrap();
    assert_eq!(standing["kind"], "verdict");
    assert_eq!(standing["record"], *verdict);
    assert_eq!(standing["at"], verdict["at"]);
}

async fn assert_two_attempt_structured_sections(
    server: &Server,
    alice: &Value,
    task_path: &str,
    (cp1_id, cp2_id): (&str, &str),
) {
    let history = list_page(server, alice, &format!("{task_path}/history"), &[]).await;
    let headlines: Vec<_> = history["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["headline"].as_str().unwrap())
        .collect();
    assert_eq!(headlines, ["Attempt 1 checkpoint", "Attempt 2 checkpoint"]);
    let with_results = list_page(server, alice, task_path, &[("include_results", "true")]).await;
    let items = with_results["results"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let (v2, v1) = (&items[0], &items[1]);
    assert_eq!(v2["version"], 2);
    assert_eq!(v2["result"]["headline"], "Attempt 2 complete");
    assert_eq!(v2["result"]["deliverables"].as_array().unwrap().len(), 2);
    assert_eq!(v2["result"]["deliverables"][0]["title"], "v1-report.txt");
    assert_eq!(
        v2["result"]["deliverables"][1]["link"]["address"],
        "https://example.com/v2-citation"
    );
    assert_eq!(v2["result"]["decisions"][0]["checkpoint"], cp2_id);
    assert_eq!(v2["result"]["verified"].as_array().unwrap().len(), 1);
    assert_eq!(v2["result"]["verified"][0]["what"], "V2 check");
    assert_eq!(v2["result"]["verified"][0]["state"], "claimed_pass");
    assert_eq!(v2["result"]["verified"][0]["checkpoint"], cp2_id);
    assert_eq!(v2["result"]["open"][0]["checkpoint"], cp2_id);
    assert_eq!(v2["result"]["next"], "Merge after approval");
    assert_eq!(v2["result"]["confidence"]["level"], "high");
    assert_eq!(v2["result"]["empty_sections"], json!([]));

    assert_eq!(v1["version"], 1);
    assert_eq!(v1["verdicts"].as_array().unwrap().len(), 1);
    assert_outline_attempts(server, alice, task_path, &v1["verdicts"][0]).await;
    assert_eq!(v1["result"]["headline"], "Attempt 1 done");
    assert_eq!(v1["result"]["deliverables"].as_array().unwrap().len(), 1);
    assert_eq!(v1["result"]["deliverables"][0]["title"], "v1-report.txt");
    assert_eq!(v1["result"]["decisions"][0]["checkpoint"], cp1_id);
    assert_eq!(v1["result"]["verified"][0]["what"], "V1 check");
    assert_eq!(v1["result"]["verified"][0]["state"], "checked");
    assert_eq!(v1["result"]["verified"][0]["checkpoint"], cp1_id);
    assert_eq!(v1["result"]["open"][0]["checkpoint"], cp1_id);
    assert_eq!(v1["result"]["open"][1]["kind"], "watch_for");
    assert_eq!(v1["result"]["next"], "Add second citation if returned");
    assert_eq!(v1["result"]["confidence"]["level"], "medium");
    assert_eq!(v1["result"]["empty_sections"], json!([]));
}
